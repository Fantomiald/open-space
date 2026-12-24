//! Links, files and folders, handed to the system.

use std::path::Path;

use rune::{FileDialogOptions, Tx};

use crate::{Atrium, Place};

#[derive(Default)]
pub struct SystemFiles;

impl Place for SystemFiles {}

/// Opens an http or https link in the browser, and nothing else; false when it was refused.
pub fn open_link(url: &str, tx: &mut Tx) -> bool {
    let web = url.split_once(':').is_some_and(|(scheme, _)| scheme.eq_ignore_ascii_case("http") || scheme.eq_ignore_ascii_case("https"));
    web && tx.open_url(url).is_ok()
}

/// Asks for a folder; `picked` is told the one chosen, and nothing when the question is closed.
pub fn pick_folder(tx: &mut Tx, picked: fn(&mut Atrium, &Path, &mut Tx)) {
    let fixed = std::env::var_os("OFFICE_ROOTS").is_some_and(|roots| !roots.is_empty());
    pick_folder_when(fixed, tx, picked);
}

fn pick_folder_when(fixed: bool, tx: &mut Tx, picked: fn(&mut Atrium, &Path, &mut Tx)) {
    if fixed {
        return;
    }
    tx.open_folder(FileDialogOptions::default(), move |app, result, tx| match result {
        Ok(Some(path)) if path.is_dir() => picked(app, &path, tx),
        Ok(Some(path)) => app.warn(&format!("The folder is no longer there: {}", path.display()), tx),
        Ok(None) => {}
        Err(error) => app.warn(&format!("The folder picker could not open: {error}"), tx),
    });
}

/// Shows a file in its folder; false when the path is refused. The system checks that it exists off the UI thread.
pub fn reveal(path: &Path) -> bool {
    rune::reveal_path(path).is_ok()
}

/// A sent file in a window of the app.
pub fn open_file(_path: &Path, _: &mut Tx) {}

/// Asks where to save a copy of a file.
pub fn save_as(path: &Path, tx: &mut Tx) {
    let source = path.to_path_buf();
    let options = FileDialogOptions {
        directory: path.parent().map(Path::to_path_buf),
        file_name: path.file_name().map(|name| name.to_string_lossy().into_owned()),
        ..FileDialogOptions::default()
    };
    tx.save_file(options, move |app: &mut Atrium, result, tx| match result {
        Ok(Some(destination)) => {
            if let (Ok(source), Ok(destination)) = (std::fs::canonicalize(&source), std::fs::canonicalize(&destination))
                && source == destination
            {
                return;
            }
            if let Err(error) = std::fs::copy(&source, &destination) {
                app.warn(&format!("The file could not be saved: {error}"), tx);
            }
        }
        Ok(None) => {}
        Err(error) => app.warn(&format!("The save dialog could not open: {error}"), tx),
    });
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::path::{Path, PathBuf};

    use rune::FileDialogKind;

    use super::{open_link, pick_folder_when, reveal, save_as};
    use crate::Atrium;
    use crate::testing::{Window, nowhere};

    thread_local! {
        static PICKED: RefCell<Vec<PathBuf>> = const { RefCell::new(Vec::new()) };
    }

    fn picked(_: &mut Atrium, path: &Path, _: &mut rune::Tx) {
        PICKED.with_borrow_mut(|picked| picked.push(path.to_path_buf()));
    }

    #[test]
    fn only_http_and_https_links_open() {
        let mut window = Window::new(nowhere().0);
        for url in ["file:///etc/hosts", "javascript:alert(1)", "mailto:a@example.com", "made-up://open", "/relative"] {
            let mut accepted = true;
            window.rt.update(|_, tx| accepted = open_link(url, tx));
            window.rt.frame(1.0 / 60.0);
            assert!(!accepted, "{url} was accepted");
            assert!(window.rt.take_url_requests().is_empty(), "{url} opened");
        }
        for url in ["https://example.com/a", "HTTP://example.com/b"] {
            let mut accepted = false;
            window.rt.update(|_, tx| accepted = open_link(url, tx));
            window.rt.frame(1.0 / 60.0);
            assert!(accepted, "{url} was refused");
            assert_eq!(window.rt.take_url_requests(), [url.to_lowercase()]);
        }
    }

    #[test]
    fn fixed_roots_hide_the_folder_picker() {
        let mut window = Window::new(nowhere().0);
        window.rt.update(|_, tx| pick_folder_when(true, tx, picked));
        assert!(window.rt.file_dialog().is_none());
    }

    #[test]
    fn cancelling_the_folder_picker_calls_back_nothing() {
        PICKED.with_borrow_mut(Vec::clear);
        let mut window = Window::new(nowhere().0);
        window.rt.update(|_, tx| pick_folder_when(false, tx, picked));
        assert_eq!(window.rt.file_dialog().map(|(kind, _)| kind), Some(FileDialogKind::Folder));
        window.rt.resolve_file_dialog(None).unwrap();
        window.rt.frame(1.0 / 60.0);
        assert!(PICKED.with_borrow(|picked| picked.is_empty()));
    }

    #[test]
    fn the_folder_picker_keeps_accents_quotes_and_spaces() {
        PICKED.with_borrow_mut(Vec::clear);
        let folder = std::env::temp_dir().join(format!("atrium-folder-{}-é 'quoted' space", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let mut window = Window::new(nowhere().0);
        window.rt.update(|_, tx| pick_folder_when(false, tx, picked));
        window.rt.resolve_file_dialog(Some(folder.clone())).unwrap();
        window.rt.frame(1.0 / 60.0);
        assert_eq!(PICKED.with_borrow(Clone::clone), [folder]);
        std::fs::remove_dir_all(PICKED.with_borrow(|picked| picked[0].clone())).unwrap();
    }

    fn folder(name: &str) -> PathBuf {
        let folder = std::env::temp_dir().join(format!("atrium-files-{}-{name}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        folder
    }

    #[test]
    fn reveal_checks_the_path_without_requiring_the_file_to_exist_yet() {
        let folder = folder("reveal");
        let gone = folder.join("gone é 'quoted' space.txt");
        assert!(reveal(&gone));
        assert!(!reveal(Path::new("")));
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn save_as_copies_a_file_with_accents_quotes_and_spaces() {
        let folder = folder("copy");
        let source = folder.join("source é 'quoted' space.txt");
        let destination = folder.join("copy é 'quoted' space.txt");
        std::fs::write(&source, "made up contents").unwrap();
        let mut window = Window::new(nowhere().0);
        window.rt.update(|_, tx| save_as(&source, tx));
        let (kind, options) = window.rt.file_dialog().expect("the save dialog");
        assert_eq!(kind, FileDialogKind::Save);
        assert_eq!(options.file_name.as_deref(), source.file_name().and_then(|name| name.to_str()));
        assert_eq!(options.directory.as_deref(), source.parent());
        window.rt.resolve_file_dialog(Some(destination.clone())).unwrap();
        window.rt.frame(1.0 / 60.0);
        assert_eq!(std::fs::read_to_string(&destination).unwrap(), "made up contents");
        assert_eq!(std::fs::read_to_string(&source).unwrap(), "made up contents");
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn cancelling_save_as_copies_nothing() {
        let folder = folder("cancel");
        let source = folder.join("source.txt");
        std::fs::write(&source, "keep me").unwrap();
        let mut window = Window::new(nowhere().0);
        window.rt.update(|_, tx| save_as(&source, tx));
        window.rt.resolve_file_dialog(None).unwrap();
        window.rt.frame(1.0 / 60.0);
        assert_eq!(std::fs::read_dir(&folder).unwrap().count(), 1);
        assert_eq!(std::fs::read_to_string(&source).unwrap(), "keep me");
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn save_as_never_truncates_the_source_it_is_copying() {
        let folder = folder("same");
        let source = folder.join("same.txt");
        std::fs::write(&source, "keep me").unwrap();
        let mut window = Window::new(nowhere().0);
        window.rt.update(|_, tx| save_as(&source, tx));
        window.rt.resolve_file_dialog(Some(source.clone())).unwrap();
        window.rt.frame(1.0 / 60.0);
        assert_eq!(std::fs::read_to_string(&source).unwrap(), "keep me");
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn save_as_does_nothing_when_the_source_has_gone() {
        let folder = folder("gone");
        let source = folder.join("gone.txt");
        let destination = folder.join("destination.txt");
        std::fs::write(&source, "made up contents").unwrap();
        let mut window = Window::new(nowhere().0);
        window.rt.update(|_, tx| save_as(&source, tx));
        std::fs::remove_file(&source).unwrap();
        window.rt.resolve_file_dialog(Some(destination.clone())).unwrap();
        window.rt.frame(1.0 / 60.0);
        assert!(!destination.exists());
        std::fs::remove_dir_all(folder).unwrap();
    }
}
