//! The app of a session's folder on its simulator: built by Xcode, installed, opened, its log followed.

pub mod build;
pub mod dropped;
pub mod find;
pub mod node;
pub mod projects;
pub mod times;

#[cfg(test)]
pub(crate) mod tests {
    /// A folder of its own with these files in it.
    pub fn folder(files: &[(&str, &str)]) -> tempfile::TempDir {
        let root = tempfile::tempdir().unwrap();
        for (name, content) in files {
            let file = root.path().join(name);
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            std::fs::write(file, content).unwrap();
        }
        root
    }
}
