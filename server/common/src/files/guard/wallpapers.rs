//! The pictures the user shows behind Snowkite, in OFFICE_DIR/wallpapers/<the start of its SHA-256>.<its format>: the
//! server names them, and no session reads them.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use shared::lists::wallpapers::is_own_wallpaper;
use shared::types::SavedWallpaper;

use super::attachments::sha256_hex;
use super::keep_once;
use super::paths::resolve_inside;

pub const MAX_WALLPAPER_BYTES: usize = 30 * 1024 * 1024;
const MAX_SIDE: u32 = 16_384;
const MAX_PIXELS: u64 = 80_000_000;

pub fn wallpapers_folder(data_dir: &Path) -> PathBuf {
    data_dir.join("wallpapers")
}

fn number(bytes: &[u8], at: usize, size: usize) -> Option<u32> {
    Some(bytes.get(at..at + size)?.iter().fold(0, |sum, byte| (sum << 8) | u32::from(*byte)))
}

fn low_first(bytes: &[u8], at: usize, size: usize) -> Option<u32> {
    Some(bytes.get(at..at + size)?.iter().rev().fold(0, |sum, byte| (sum << 8) | u32::from(*byte)))
}

fn size_of_jpeg(bytes: &[u8]) -> Option<(u32, u32)> {
    let mut at = 2;
    loop {
        if *bytes.get(at)? != 0xff {
            return None;
        }
        let marker = *bytes.get(at + 1)?;
        match marker {
            0xff => at += 1,
            0x01 | 0xd0..=0xd7 => at += 2,
            0xc0..=0xc3 | 0xc5..=0xc7 | 0xc9..=0xcb | 0xcd..=0xcf => return Some((number(bytes, at + 7, 2)?, number(bytes, at + 5, 2)?)),
            _ => at += 2 + number(bytes, at + 2, 2).filter(|length| *length >= 2)? as usize,
        }
    }
}

fn size_of_webp(bytes: &[u8]) -> Option<(u32, u32)> {
    match bytes.get(12..16)? {
        b"VP8 " if bytes.get(23..26)? == [0x9d, 0x01, 0x2a] => Some((low_first(bytes, 26, 2)? & 0x3fff, low_first(bytes, 28, 2)? & 0x3fff)),
        b"VP8L" if *bytes.get(20)? == 0x2f => {
            let both = low_first(bytes, 21, 4)?;
            Some(((both & 0x3fff) + 1, ((both >> 14) & 0x3fff) + 1))
        }
        b"VP8X" => Some((low_first(bytes, 24, 3)? + 1, low_first(bytes, 27, 3)? + 1)),
        _ => None,
    }
}

/// The format of a picture both windows can show, told by what it holds and never by its name.
fn format_of(bytes: &[u8]) -> Option<&'static str> {
    let (format, (width, height)) = if bytes.starts_with(b"\x89PNG\r\n\x1a\n") && bytes.get(12..16)? == b"IHDR" {
        ("png", (number(bytes, 16, 4)?, number(bytes, 20, 4)?))
    } else if bytes.starts_with(&[0xff, 0xd8, 0xff]) {
        ("jpg", size_of_jpeg(bytes)?)
    } else if bytes.starts_with(b"RIFF") && bytes.get(8..12)? == b"WEBP" {
        ("webp", size_of_webp(bytes)?)
    } else {
        return None;
    };
    let fits = |side| (1..=MAX_SIDE).contains(&side);
    (fits(width) && fits(height) && u64::from(width) * u64::from(height) <= MAX_PIXELS).then_some(format)
}

/// Keeps a picture and returns its id, or None when it is not one that can be shown.
pub fn save_wallpaper(folder: &Path, bytes: &[u8]) -> io::Result<Option<String>> {
    let Some(format) = format_of(bytes) else { return Ok(None) };
    let id = format!("{}.{format}", &sha256_hex(bytes)[..16]);
    keep_once(folder, &id, bytes)?;
    Ok(Some(id))
}

pub fn wallpaper_path(folder: &Path, id: &str) -> Option<PathBuf> {
    resolve_inside(folder, Some(id).filter(|id| is_own_wallpaper(id))?).filter(|file| file.is_file())
}

/// Removes the pictures taken off the list.
pub fn drop_wallpapers(folder: &Path, before: &[SavedWallpaper], after: &[SavedWallpaper]) -> io::Result<()> {
    let gone = before.iter().filter(|was| is_own_wallpaper(&was.id) && after.iter().all(|kept| kept.id != was.id));
    for wallpaper in gone {
        match fs::remove_file(folder.join(&wallpaper.id)) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error),
            _ => {}
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The head of a PNG of this size: all that is read of it here.
    fn png(width: u32, height: u32) -> Vec<u8> {
        [b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR".as_slice(), &width.to_be_bytes(), &height.to_be_bytes(), b"\x08\x06\0\0\0"].concat()
    }

    #[test]
    fn takes_a_picture_by_what_it_holds() {
        let jpeg = [&[0xff, 0xd8, 0xff, 0xe0, 0, 4, 1, 1, 0xff, 0xc2, 0, 17, 8, 0x04, 0x38, 0x07, 0x80][..], &[0; 12]].concat();
        let lossy = [b"RIFF\0\0\0\0WEBPVP8 \0\0\0\0\0\0\0\x9d\x01\x2a".as_slice(), &[0x80, 0x07, 0x38, 0x04]].concat();
        let large = [b"RIFF\0\0\0\0WEBPVP8X\x0a\0\0\0\0\0\0\0".as_slice(), &[0xff, 0x09, 0, 0x3f, 0x06, 0]].concat();
        assert_eq!((size_of_jpeg(&jpeg), size_of_webp(&lossy), size_of_webp(&large)), (Some((1920, 1080)), Some((1920, 1080)), Some((2560, 1600))));
        assert_eq!([&jpeg, &lossy, &large, &png(10, 10)].map(|bytes| format_of(bytes)), [Some("jpg"), Some("webp"), Some("webp"), Some("png")]);
    }

    #[test]
    fn refuses_what_is_no_picture_or_is_too_large() {
        for bytes in [
            b"".as_slice(),
            b"<svg/>",
            b"\x89PNG\r\n\x1a\n",
            b"\xff\xd8\xff",
            b"\xff\xd8\xff\xe0\0\0",
            b"RIFF\0\0\0\0WEBPVP8 ",
            b"GIF89a",
            &png(0, 10),
            &png(20_000, 10),
            &png(16_000, 16_000),
        ] {
            assert_eq!(format_of(bytes), None, "{bytes:?}");
        }
    }

    #[test]
    fn keeps_a_picture_once_and_removes_it_with_its_line() {
        let folder = tempfile::tempdir().unwrap();
        let folder = folder.path().join("wallpapers");
        let id = save_wallpaper(&folder, &png(10, 10)).unwrap().unwrap();
        assert_eq!(save_wallpaper(&folder, &png(10, 10)).unwrap().as_deref(), Some(id.as_str()));
        let other = save_wallpaper(&folder, &png(20, 10)).unwrap().unwrap();
        assert_eq!(save_wallpaper(&folder, b"nothing").unwrap(), None);
        for asked in ["../settings.json", "", "eclipse", "0123456789abcdef.png/../x.png"] {
            assert_eq!(wallpaper_path(&folder, asked), None, "{asked}");
        }
        assert!(wallpaper_path(&folder, &id).is_some());

        std::fs::write(folder.parent().unwrap().join("settings.json"), "{}").unwrap();
        let line = |id: &str| SavedWallpaper { id: id.to_owned(), name: "Sea".to_owned() };
        drop_wallpapers(&folder, &[line(&id), line(&other), line("../settings.json")], &[line(&other)]).unwrap();
        assert_eq!((wallpaper_path(&folder, &id), wallpaper_path(&folder, &other).is_some()), (None, true));
        assert!(folder.parent().unwrap().join("settings.json").exists());
        drop_wallpapers(&folder, &[line(&id)], &[]).unwrap();
    }
}
