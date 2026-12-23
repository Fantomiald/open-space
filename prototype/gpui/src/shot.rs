//! `--shot`: a picture of the hidden window, for when the screen cannot be looked at. A web view is not in it.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use gpui_kit::*;

const FRAME: Duration = Duration::from_millis(16);

/// Draws the window until `after`, writes its picture to `file` and quits.
pub fn take(file: PathBuf, after: Duration, window: &mut Window, cx: &mut App) {
    let until = Instant::now() + after;
    window
        .spawn(cx, async move |cx| {
            loop {
                // a hidden window is given no frame: it is drawn by hand
                cx.background_executor().timer(FRAME).await;
                let last = Instant::now() >= until;
                let saved = cx.update(|window, cx| {
                    window.draw(cx).clear(cx);
                    last.then(|| window.render_to_image().and_then(|picture| Ok(picture.save(&file)?)))
                });
                match saved {
                    Ok(None) => continue,
                    Ok(Some(Ok(()))) => {}
                    Ok(Some(Err(error))) | Err(error) => {
                        eprintln!("the picture was not written: {error}");
                        std::process::exit(1);
                    }
                }
                cx.update(|_, cx| cx.quit()).ok();
                return;
            }
        })
        .detach();
}
