//! shared/folders.ts

use super::worktrees::is_inside;

/// The folder a session runs in when none is given: the one chosen in the settings while it is still allowed, else the
/// first root.
pub fn default_folder<'a>(roots: &'a [String], chosen: &'a str) -> &'a str {
    if !chosen.is_empty() && roots.iter().any(|root| is_inside(chosen, root)) { chosen } else { roots.first().map_or("", String::as_str) }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// keeps a Windows default folder inside an allowed root and rejects a sibling or another drive
    #[test]
    fn keeps_a_windows_default_folder_inside_a_root() {
        let roots = ["D:\\Code".to_owned(), "C:\\Projects".to_owned()];
        assert_eq!(default_folder(&roots, "c:/projects/mobile"), "c:/projects/mobile");
        assert_eq!(default_folder(&roots, "C:\\Projects-old"), roots[0]);
        assert_eq!(default_folder(&roots, "E:\\Projects"), roots[0]);
        assert_eq!(default_folder(&roots, ""), roots[0]);
        assert_eq!(default_folder(&[], "/x"), "");
    }
}
