//! Absolute filesystem paths used in settings (shared/paths.ts).

use super::js;

/// "/…", "C:\…" or "\\server\share…".
pub fn is_absolute_path(value: &str) -> bool {
    let drive = matches!(value.as_bytes(), [letter, b':', b'\\' | b'/', ..] if letter.is_ascii_alphabetic());
    let share = value.strip_prefix(r"\\").and_then(|rest| rest.split_once('\\')).is_some_and(|(server, share)| !server.is_empty() && !share.is_empty() && !share.starts_with('\\'));
    value.starts_with('/') || drive || share
}

/// A full path or one from the home ("~/…"), as typed in the settings.
pub fn is_full_path(value: &str) -> bool {
    let from_home = value == "~" || value.starts_with("~/") || value.starts_with("~\\");
    js::len(value) <= 1000 && !value.contains('\0') && (is_absolute_path(value) || from_home)
}

/// "~" is the home, followed by / or, on Windows, \.
pub fn expand_home_path(value: &str, home: &str) -> String {
    match value.strip_prefix('~') {
        Some("") => home.to_owned(),
        Some(rest) if rest.starts_with(['\\', '/']) => format!("{}{rest}", home.strip_suffix(['\\', '/']).unwrap_or(home)),
        _ => value.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// accepts native Windows notes paths, while rejecting relative paths and NULs
    #[test]
    fn accepts_windows_notes_paths() {
        for folder in ["D:\\Mes notes", "C:/Users/Test/Journal", "\\\\server\\share\\notes", "~/Journal", "~\\Journal"] {
            assert!(is_full_path(folder), "{folder}");
        }
        for folder in ["C:notes", "notes/journal", "D:\\notes\0", "~someone/notes"] {
            assert!(!is_full_path(folder), "{folder}");
        }
        assert_eq!(expand_home_path("~\\Journal", "C:\\Users\\Test"), "C:\\Users\\Test\\Journal");
        assert_eq!(expand_home_path("~", "C:\\Users\\Test"), "C:\\Users\\Test");
    }

    #[test]
    fn takes_a_full_path_of_a_reasonable_length_only() {
        assert!(is_full_path(&format!("/{}", "é".repeat(999))));
        assert!(!is_full_path(&format!("/{}", "é".repeat(1000))));
        assert!(!is_absolute_path("\\\\server"));
        assert!(is_absolute_path("c:\\"));
        assert_eq!(expand_home_path("~/x", "/home/a/"), "/home/a/x");
        assert_eq!(expand_home_path("~someone", "/home/a"), "~someone");
    }
}
