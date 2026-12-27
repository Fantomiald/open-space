//! The decoding by VideoToolbox. A frame stays where the system decoded it, and is drawn from there.

use std::ptr::{self, NonNull};
use std::sync::{Arc, Mutex, PoisonError};

use block2::RcBlock;
use objc2_core_foundation::{CFArray, CFDictionary, CFNumber, CFRetained, CFString, CFType};
use objc2_core_media::{CMBlockBuffer, CMFormatDescription, CMSampleBuffer, CMTime, CMVideoFormatDescriptionCreateFromH264ParameterSets, kCMBlockBufferAssureMemoryNowFlag};
use objc2_core_video::{
    CVImageBuffer, kCVPixelBufferIOSurfacePropertiesKey, kCVPixelBufferPixelFormatTypeKey, kCVPixelFormatType_420YpCbCr8BiPlanarFullRange,
    kCVPixelFormatType_420YpCbCr8BiPlanarVideoRange,
};
use objc2_video_toolbox::{VTDecodeFrameFlags, VTDecodeInfoFlags, VTDecompressionSession};
use rune::NativeSurface;
use rune::native_surface::macos::{CFRetained as Kept, CVPixelBuffer, PixelBuffer};
use rune::native_surface::{ByteFrame, ColorInfo, Format, Transfer};
use snowkite_core::net::video::{Description, NotAVideo, Player, read_description};
use snowkite_core::state::workspace::picture::Frame;

pub(super) struct Screen {
    surface: NativeSurface,
    decoder: Option<Decoder>,
    drawn: u64,
}

impl Screen {
    pub fn new(surface: NativeSurface) -> Self {
        Self { surface, decoder: None, drawn: 0 }
    }
}

impl Player for Screen {
    fn seed(&mut self, picture: Frame) {
        self.drawn += 1;
        // one that cannot be drawn is not missed: the video follows
        let _ = self.surface.push_bytes(ByteFrame::new(picture.width, picture.height, Format::Rgbx, ColorInfo::default(), [picture.rgba, vec![]]), self.drawn);
    }

    fn describe(&mut self, description: &[u8]) -> Result<(), NotAVideo> {
        self.decoder = None;
        self.decoder = Some(read_description(description).and_then(|description| Decoder::new(&description)).ok_or(NotAVideo)?);
        Ok(())
    }

    fn frame(&mut self, frame: &[u8]) -> Result<bool, NotAVideo> {
        let Some(picture) = self.decoder.as_ref().ok_or(NotAVideo)?.decode(frame)? else { return Ok(false) };
        self.drawn += 1;
        self.surface.push(picture, self.drawn).map_err(|_| NotAVideo)?;
        Ok(true)
    }
}

struct Decoder {
    session: CFRetained<VTDecompressionSession>,
    format: CFRetained<CMFormatDescription>,
}

// SAFETY: neither is bound to the thread it was made on, and a `Decoder` is used by one thread at a time.
unsafe impl Send for Decoder {}

impl Drop for Decoder {
    fn drop(&mut self) {
        // SAFETY: the session is alive, and nothing is asked of it after.
        unsafe { self.session.invalidate() }
    }
}

/// What a function of the system made, which this program then owns; None when it failed.
fn made<T: objc2_core_foundation::Type>(status: i32, made: *mut T) -> Option<CFRetained<T>> {
    // SAFETY: called with what a `Create` function has just written, null when it made nothing.
    (status == 0).then(|| NonNull::new(made))?.map(|made| unsafe { CFRetained::from_raw(made) })
}

/// The picture with the colours the device drew: a video says BT.709 of a screen whose pixels went into it as they were, in
/// sRGB. Taken at its word, its half-tones are paler than those of the pictures.
fn as_drawn(picture: Kept<CVPixelBuffer>) -> Result<PixelBuffer, String> {
    let picture = PixelBuffer::new(picture)?;
    let color = picture.color()?;
    Ok(if color.transfer == Transfer::Bt709 { picture.with_color(ColorInfo { transfer: Transfer::Srgb, ..color }) } else { picture })
}

impl Decoder {
    fn new(description: &Description<'_>) -> Option<Self> {
        let sets: Vec<NonNull<u8>> = description.sets.iter().map(|set| NonNull::from(*set).cast()).collect();
        let sizes: Vec<usize> = description.sets.iter().map(|set| set.len()).collect();
        if sizes.is_empty() || sizes.contains(&0) {
            return None;
        }
        let mut format: *const CMFormatDescription = ptr::null();
        // SAFETY: `sets` and `sizes` are as long as they are said to be, and outlive the call, which copies them.
        let status = unsafe {
            CMVideoFormatDescriptionCreateFromH264ParameterSets(
                None,
                sets.len(),
                NonNull::new(sets.as_ptr().cast_mut())?,
                NonNull::new(sizes.as_ptr().cast_mut())?,
                i32::from(description.length_size),
                NonNull::from(&mut format),
            )
        };
        let format = made(status, format.cast_mut())?;

        // as the video has them, in full or video range, where they can be drawn without a copy
        let formats = [kCVPixelFormatType_420YpCbCr8BiPlanarVideoRange, kCVPixelFormatType_420YpCbCr8BiPlanarFullRange].map(|format| CFNumber::new_i64(i64::from(format)));
        let (formats, shared) = (CFArray::from_retained_objects(&formats), CFDictionary::<CFString, CFType>::empty());
        // SAFETY: both are constants of CoreVideo.
        let keys: [&CFString; 2] = unsafe { [kCVPixelBufferPixelFormatTypeKey, kCVPixelBufferIOSurfacePropertiesKey] };
        let values: [&CFType; 2] = [formats.as_opaque().as_ref(), shared.as_opaque().as_ref()];
        let wanted = CFDictionary::from_slices(&keys, &values);
        let mut session = ptr::null_mut();
        // SAFETY: the keys and values of `wanted` are those CoreVideo names; without a callback, each frame has its own.
        let status = unsafe { VTDecompressionSession::create(None, &format, None, Some(wanted.as_opaque()), ptr::null(), NonNull::from(&mut session)) };
        Some(Self { session: made(status, session)?, format })
    }

    /// The picture of the next frame; None when it has none to show. It is waited for.
    fn decode(&self, frame: &[u8]) -> Result<Option<PixelBuffer>, NotAVideo> {
        let sample = self.sample(frame).ok_or(NotAVideo)?;
        let answer = Arc::new(Mutex::new(Ok(None)));
        let told = answer.clone();
        let output = RcBlock::new(move |status: i32, _: VTDecodeInfoFlags, picture: *mut CVImageBuffer, _: CMTime, _: CMTime| {
            // SAFETY: the picture is null or alive for the time of this call, and is kept from here on. The decoder writes
            // in it no more, nor uses its memory again while it is kept.
            let picture = unsafe { Kept::from_get_rule(picture.cast_const().cast()) };
            let picture = picture.map(|picture| as_drawn(picture).map_err(|_| NotAVideo)).transpose();
            *told.lock().unwrap_or_else(PoisonError::into_inner) = if status == 0 { picture } else { Err(NotAVideo) };
        });
        // SAFETY: the session has no callback of its own; without a flag, `output` has run once this returns.
        let status = unsafe { self.session.decode_frame_with_output_handler(&sample, VTDecodeFrameFlags::empty(), ptr::null_mut(), RcBlock::as_ptr(&output)) };
        if status != 0 {
            return Err(NotAVideo);
        }
        std::mem::replace(&mut *answer.lock().unwrap_or_else(PoisonError::into_inner), Ok(None))
    }

    /// The frame as the system takes it, its bytes copied.
    fn sample(&self, frame: &[u8]) -> Option<CFRetained<CMSampleBuffer>> {
        let size = frame.len();
        if size == 0 {
            return None;
        }
        let mut block = ptr::null_mut();
        // SAFETY: with no memory given, the block has its own, of the size asked.
        let status = unsafe {
            CMBlockBuffer::create_with_memory_block(None, ptr::null_mut(), size, None, ptr::null(), 0, size, kCMBlockBufferAssureMemoryNowFlag, NonNull::from(&mut block))
        };
        let block = made(status, block)?;
        // SAFETY: the block is as long as the frame.
        if unsafe { CMBlockBuffer::replace_data_bytes(NonNull::from(frame).cast(), &block, 0, size) } != 0 {
            return None;
        }
        let mut sample = ptr::null_mut();
        // SAFETY: one sample, of the size given, with no time: it is shown as soon as it comes.
        let status = unsafe { CMSampleBuffer::create_ready(None, Some(&block), Some(&self.format), 1, 0, ptr::null(), 1, &raw const size, NonNull::from(&mut sample)) };
        made(status, sample)
    }
}
