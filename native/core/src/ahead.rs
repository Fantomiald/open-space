//! For tests only: the files of the page at the commit of main the window is ahead of this branch on
//! (`native/main-ahead.txt`, see `native/tools/ahead.ts`). Without that file, the branch's own.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::OnceLock;

/// The repository, or the folder the script wrote: asked once by a test program.
pub fn page_root() -> &'static Path {
    static ROOT: OnceLock<PathBuf> = OnceLock::new();
    ROOT.get_or_init(|| {
        let script = concat!(env!("CARGO_MANIFEST_DIR"), "/../tools/ahead.ts");
        let done = Command::new("node").arg(script).output().expect("node runs native/tools/ahead.ts");
        assert!(done.status.success(), "{}", String::from_utf8_lossy(&done.stderr));
        PathBuf::from(String::from_utf8(done.stdout).expect("a folder in UTF-8").trim_end())
    })
}

/// The text of a file of the page, from the root of the repository: `page("src/state/mods.ts")`.
pub fn page(path: &str) -> String {
    std::fs::read_to_string(page_root().join(path)).unwrap_or_else(|error| panic!("{path}: {error}"))
}

#[cfg(test)]
mod tests {
    use super::{page, page_root};

    #[test]
    fn the_page_is_read_from_the_folder_the_script_names() {
        let repository = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let ahead = repository.join("native/main-ahead.txt").exists();
        let root = if ahead { repository.join("native/target/main") } else { repository };
        assert_eq!(page_root().canonicalize().unwrap(), root.canonicalize().unwrap());
        assert_eq!(page("package.json"), std::fs::read_to_string(root.join("package.json")).unwrap());
    }

    #[test]
    #[should_panic(expected = "src/no-such-file.ts")]
    fn a_file_that_is_not_there_is_named() {
        page("src/no-such-file.ts");
    }
}
