//! Path guards. Everything is compared on real paths (symlinks resolved), never on lexical ones: a symlink created inside
//! an allowed folder must not be able to lead outside of it.

use std::collections::HashSet;
use std::ffi::OsString;
use std::fs;
use std::io;
use std::path::{Component, Path, PathBuf};
use std::sync::LazyLock;

use shared::lists::paths::expand_home_path;
use shared::types::{Num, RootSuggestion};

use crate::base::{config, text};

/// As many links as the system follows before it gives up.
const MAX_LINKS: usize = 40;

/// `path.resolve`: absolute, with no `.` nor `..` left, without following links.
pub(super) fn resolve(path: &Path) -> PathBuf {
    config::resolve(&path.to_string_lossy())
}

/// True when `child` is `parent` or inside it. Both must already be real paths. As `path.relative`, Windows takes no
/// account of case.
pub fn is_within(parent: &Path, child: &Path) -> bool {
    let (parent, child) = (resolve(parent), resolve(child));
    let same = |a: Component, b: Component| if cfg!(windows) { a.as_os_str().to_string_lossy().to_lowercase() == b.as_os_str().to_string_lossy().to_lowercase() } else { a == b };
    let mut inside = child.components();
    parent.components().all(|part| inside.next().is_some_and(|other| same(part, other)))
}

/// `\\?\C:\x` as `C:\x` and `\\?\UNC\host\x` as `\\host\x`; None for any other text.
fn without_verbatim(path: &str) -> Option<String> {
    let rest = path.strip_prefix(r"\\?\")?;
    match rest.strip_prefix(r"UNC\") {
        Some(share) => Some(format!(r"\\{share}")),
        None => (rest.as_bytes().get(1) == Some(&b':')).then(|| rest.to_owned()),
    }
}

/// What a link says it leads to. Windows answers a junction with a verbatim path.
fn link_target(link: &Path) -> io::Result<PathBuf> {
    let target = fs::read_link(link)?;
    Ok(if cfg!(windows) { without_verbatim(&target.to_string_lossy()).map_or(target, PathBuf::from) } else { target })
}

/// `realpathSync`: the path with every link followed, an error when it does not exist. The names stay as they were asked,
/// as node gives them (and a drive of Windows keeps its letter, which `fs::canonicalize` does not).
pub fn real_path(path: &Path) -> io::Result<PathBuf> {
    let mut asked = resolve(path);
    for _ in 0..=MAX_LINKS {
        let mut walked = PathBuf::new();
        let mut parts = asked.components();
        let mut leads_to = None;
        while let Some(part) = parts.next() {
            let next = walked.join(part);
            if matches!(part, Component::Normal(_)) && fs::symlink_metadata(&next)?.is_symlink() {
                // a loop or a link to nothing is refused here
                fs::metadata(&next)?;
                let target = resolve(&walked.join(link_target(&next)?));
                let after = parts.as_path();
                leads_to = Some(if after.as_os_str().is_empty() { target } else { resolve(&target.join(after)) });
                break;
            }
            walked = next;
        }
        match leads_to {
            // the new path is walked from its root again: it may go through other links
            Some(path) => asked = path,
            None => return fs::metadata(&walked).map(|_| walked),
        }
    }
    Err(io::Error::other("too many symbolic links"))
}

/// The path under the names the disk itself gives. A Mac and Windows read one file under several spellings (letter case,
/// form of the accents, short names): to know whether two paths are one, both are taken through this. What does not exist
/// yet stays as written.
pub(super) fn on_disk(path: &Path) -> PathBuf {
    let mut missing = Vec::new();
    let mut at = path;
    loop {
        if let Ok(found) = fs::canonicalize(at) {
            return missing.iter().rev().fold(found, |folder, name| folder.join(name));
        }
        let (Some(parent), Some(name)) = (at.parent(), at.file_name()) else { return path.to_owned() };
        missing.push(name);
        at = parent;
    }
}

/// Resolves `candidate` against `root`, following symlinks. Returns the real path, or None if it does not exist or leaves
/// `root`.
pub fn resolve_inside(root: &Path, candidate: &str) -> Option<PathBuf> {
    let root = real_path(root).ok()?;
    let real = real_path(&root.join(candidate)).ok()?;
    is_within(&root, &real).then_some(real)
}

/// The real path of an existing regular file whose real name ends with `extension` (a link named so but leading to
/// something else does not count), otherwise None.
pub fn resolve_file_with(file: &Path, extension: &str) -> Option<PathBuf> {
    let real = real_path(file).ok()?;
    (real.to_string_lossy().to_lowercase().ends_with(extension) && real.is_file()).then_some(real)
}

/// The real path of an existing directory named by a full path from the settings ("~" is the home), otherwise None.
/// For folders the user picks outside the session roots (the automatons'), which Snowkite only reads.
pub fn resolve_directory(directory: &str, home: &str) -> Option<PathBuf> {
    let expanded = PathBuf::from(expand_home_path(text::trim(directory), home));
    if !expanded.has_root() {
        return None;
    }
    real_path(&expanded).ok().filter(|real| real.is_dir())
}

/// The real path of an existing directory that lies inside one of the allowed roots, otherwise None.
fn directory_inside(directory: &Path, roots: &[PathBuf]) -> Option<PathBuf> {
    if !directory.has_root() {
        return None;
    }
    let real = real_path(directory).ok().filter(|real| real.is_dir())?;
    roots.iter().any(|root| real_path(root).is_ok_and(|root| is_within(&root, &real))).then_some(real)
}

/// The same for a directory as a client names it: "~" is the home, as the page shows it.
pub fn resolve_allowed_directory(directory: &str, roots: &[PathBuf], home: &str) -> Option<PathBuf> {
    directory_inside(Path::new(&expand_home_path(directory, home)), roots)
}

/// The entries of a folder, in the order node lists them.
pub(super) fn entries(folder: &Path) -> io::Result<Vec<(OsString, fs::FileType)>> {
    let mut entries = fs::read_dir(folder)?.map(|entry| entry.and_then(|entry| Ok((entry.file_name(), entry.file_type()?)))).collect::<io::Result<Vec<_>>>()?;
    entries.sort_by(|a, b| a.0.cmp(&b.0));
    Ok(entries)
}

/// `list.sort()`: by UTF-16 units.
pub(super) fn utf16_order(a: &str, b: &str) -> std::cmp::Ordering {
    a.encode_utf16().cmp(b.encode_utf16())
}

/// Build output folders: hidden, unless the folder is itself a project (a real project can be named `build`).
const BUILD_FOLDERS: [&str; 9] = ["bin", "obj", "dist", "build", "out", "target", "packages", "venv", "__pycache__"];

/// Folders never offered for a new session: dependencies, hidden folders, "_" ones (templates, archives), and build
/// folders that are no project.
fn is_offered(parent: &Path, name: &str) -> bool {
    name != "node_modules" && !name.starts_with('.') && !name.starts_with('_') && (!BUILD_FOLDERS.contains(&name) || is_project(&parent.join(name)))
}

fn offered_children(directory: &Path, root: &Path) -> Vec<PathBuf> {
    let mut names: Vec<String> = entries(directory)
        .unwrap_or_default()
        .into_iter()
        .filter(|(name, kind)| (kind.is_dir() || kind.is_symlink()) && is_offered(directory, &name.to_string_lossy()))
        .map(|(name, _)| name.to_string_lossy().into_owned())
        .collect();
    names.sort_by(|a, b| utf16_order(a, b));
    let roots = [root.to_owned()];
    names.iter().filter_map(|name| directory_inside(&directory.join(name), &roots)).collect()
}

/// What makes a folder a project.
const PROJECT_MARKERS: [&str; 18] = [
    ".git",
    "package.json",
    "pyproject.toml",
    "requirements.txt",
    "Cargo.toml",
    "go.mod",
    "Gemfile",
    "composer.json",
    "pubspec.yaml",
    "pom.xml",
    "build.gradle",
    "Package.swift",
    "CMakeLists.txt",
    "docker-compose.yml",
    "docker-compose.yaml",
    "compose.yml",
    "compose.yaml",
    "deno.json",
];
/// File extensions that make a folder a project (.NET, Unreal, Xcode).
const PROJECT_SUFFIXES: [&str; 7] = [".xcodeproj", ".sln", ".csproj", ".fsproj", ".vbproj", ".vcxproj", ".uproject"];
/// Folders of a home that hold no code, or that the system keeps for itself.
const NOT_FOR_CODE: [&str; 13] =
    ["Applications", "Library", "Movies", "Music", "Pictures", "Public", "Downloads", "Applications (Parallels)", "AppData", "Contacts", "Links", "Saved Games", "Searches"];
/// Folders macOS asks the user's permission to read: offered without looking inside (`projects` -1), so no dialog pops up.
/// On Windows, the system's own Desktop and Documents take their place, wherever they were moved.
const PROTECTED: [&str; 2] = ["Desktop", "Documents"];

fn has_entry(directory: &Path, wanted: impl Fn(&str) -> bool) -> bool {
    entries(directory).is_ok_and(|entries| entries.iter().any(|(name, _)| wanted(&name.to_string_lossy())))
}

fn is_project(directory: &Path) -> bool {
    has_entry(directory, |name| PROJECT_MARKERS.contains(&name) || PROJECT_SUFFIXES.iter().any(|suffix| name.ends_with(suffix)))
}

/// A Visual Studio solution groups several projects, each in its own sub-folder.
fn has_solution(directory: &Path) -> bool {
    has_entry(directory, |name| name.ends_with(".sln"))
}

/// True for a linked worktree (git worktree add): its .git is a file pointing into <repo>/.git/worktrees/<name>.
/// A submodule's .git is a file too, but points into .git/modules: it stays offered.
fn is_linked_worktree(directory: &Path) -> bool {
    static POINTS_INTO_WORKTREES: LazyLock<fancy_regex::Regex> =
        LazyLock::new(|| fancy_regex::Regex::new(r"(?m)^gitdir:.*[\\/]worktrees[\\/][^\\/]+[\\/]?\s*$").expect("a fixed pattern"));
    super::read_regular(&directory.join(".git")).is_some_and(|content| POINTS_INTO_WORKTREES.is_match(&content).unwrap_or(false))
}

/// The choices for a new session, as real paths: the sub-folders of each root and, for those that are not projects
/// themselves, their own sub-folders (many first-level folders hold several projects, e.g. atlas/mobile). The roots
/// themselves are not offered, nor linked worktrees: they belong to their repository. A solution (.sln) keeps the
/// sub-folders that are projects.
pub fn list_project_directories(roots: &[PathBuf], limit: usize) -> Vec<PathBuf> {
    let mut found = Vec::new();
    for root in roots {
        let Ok(root) = real_path(root) else { continue };
        let offered = |directory: &Path| offered_children(directory, &root).into_iter().filter(|child| !is_linked_worktree(child)).collect::<Vec<_>>();
        for child in offered(&root) {
            let inside = if has_solution(&child) {
                offered(&child).into_iter().filter(|folder| is_project(folder)).collect()
            } else if is_project(&child) {
                Vec::new()
            } else {
                offered(&child)
            };
            found.push(child);
            found.extend(inside);
        }
    }
    let mut seen = HashSet::new();
    found.retain(|folder| seen.insert(folder.clone()));
    found.truncate(limit);
    found
}

/// The folders of the home worth offering at the first start as places for sessions to run in: those holding projects
/// (at their first or second level), the ones with the most first, then Desktop and Documents, unread. Read-only.
pub fn suggest_roots(home: &Path, known_folders: Option<&[String]>) -> Vec<RootSuggestion> {
    let Ok(entries) = entries(home) else { return Vec::new() };
    let suggestion = |folder: &Path, projects: f64| RootSuggestion { path: folder.to_string_lossy().into_owned(), projects: Num(projects) };
    let mut offered = Vec::new();
    for (name, kind) in entries {
        let name = name.to_string_lossy().into_owned();
        if !kind.is_dir() || !is_offered(home, &name) || NOT_FOR_CODE.contains(&name.as_str()) {
            continue;
        }
        let folder = home.join(&name);
        if PROTECTED.contains(&name.as_str()) {
            if known_folders.is_none() {
                offered.push(suggestion(&folder, -1.0));
            }
            continue;
        }
        if known_folders.is_some_and(|known| name.starts_with("OneDrive") || known.iter().any(|known| is_within(&folder, Path::new(known)))) {
            continue;
        }
        let projects =
            offered_children(&folder, &folder).iter().filter(|child| is_project(child) || offered_children(child, &folder).iter().any(|inner| is_project(inner))).count();
        if projects > 0 {
            offered.push(suggestion(&folder, projects as f64));
        }
    }
    let mut seen = HashSet::new();
    for folder in known_folders.unwrap_or_default().iter().filter(|folder| seen.insert(folder.as_str())) {
        // missing folders are not offered
        if let Ok(real) = real_path(Path::new(folder))
            && Path::new(folder).is_dir()
        {
            offered.push(suggestion(&real, -1.0));
        }
    }
    offered.sort_by(|a, b| b.projects.0.total_cmp(&a.projects.0));
    offered
}

#[cfg(any(test, feature = "testing"))]
pub mod testing {
    use std::fs;
    use std::path::Path;
    #[cfg(windows)]
    use std::path::PathBuf;

    pub fn link(target: impl AsRef<Path>, at: impl AsRef<Path>) {
        let (target, at) = (target.as_ref(), at.as_ref());
        #[cfg(unix)]
        std::os::unix::fs::symlink(target, at).unwrap();
        #[cfg(windows)]
        {
            // a link of Windows does not resolve with "/" in it
            let target = PathBuf::from(target.to_string_lossy().replace('/', "\\"));
            if at.parent().unwrap().join(&target).is_dir() {
                std::os::windows::fs::symlink_dir(target, at).unwrap();
            } else {
                std::os::windows::fs::symlink_file(target, at).unwrap();
            }
        }
    }

    /// Writes a file and the folders it needs.
    pub fn put(file: impl AsRef<Path>, content: &str) {
        fs::create_dir_all(file.as_ref().parent().unwrap()).unwrap();
        fs::write(file, content).unwrap();
    }
}

#[cfg(test)]
pub(crate) mod tests {
    pub(crate) use super::testing::{link, put};
    use super::*;
    use std::fs;

    /// A temporary folder, and its real path.
    pub(crate) fn temporary() -> (tempfile::TempDir, PathBuf) {
        let folder = tempfile::tempdir().unwrap();
        let real = real_path(folder.path()).unwrap();
        (folder, real)
    }

    fn made(folder: PathBuf) -> PathBuf {
        fs::create_dir_all(&folder).unwrap();
        folder
    }

    struct Tree {
        _folder: tempfile::TempDir,
        base: PathBuf,
        root: PathBuf,
        outside: PathBuf,
    }

    fn tree() -> Tree {
        let (folder, base) = temporary();
        let (root, outside) = (base.join("root"), base.join("outside"));
        put(root.join("project/file.txt"), "inside");
        put(outside.join("secret.txt"), "secret");
        link(outside.join("secret.txt"), root.join("project/link-to-secret.txt"));
        link(&outside, root.join("link-to-outside-dir"));
        link(root.join("project"), root.join("link-to-project"));
        made(base.join("root-evil"));
        Tree { _folder: folder, base, root, outside }
    }

    fn text(path: &Path) -> &str {
        path.to_str().unwrap()
    }

    fn allowed(directory: &Path, roots: &[&Path], home: &Path) -> Option<PathBuf> {
        let roots: Vec<PathBuf> = roots.iter().map(|root| root.to_path_buf()).collect();
        resolve_allowed_directory(text(directory), &roots, text(home))
    }

    fn listed(root: &Path) -> Vec<PathBuf> {
        list_project_directories(&[root.to_path_buf()], 1000)
    }

    fn joined(base: &Path, names: &[&str]) -> Vec<PathBuf> {
        names.iter().map(|name| base.join(name)).collect()
    }

    /// is lexically strict about siblings sharing a prefix
    #[test]
    fn is_strict_about_siblings() {
        for (child, inside) in [("/a/root", true), ("/a/root/x/y", true), ("/a/root-evil", false), ("/a", false), ("/a/root/..foo", true), ("/a/root/../x", false)] {
            assert_eq!(is_within(Path::new("/a/root"), Path::new(child)), inside, "{child}");
        }
    }

    /// returns the real path of a file inside the root
    #[test]
    fn returns_the_real_path_of_a_file_inside() {
        let tree = tree();
        assert_eq!(resolve_inside(&tree.root, "project/file.txt"), Some(tree.root.join("project/file.txt")));
    }

    /// refuses dot-dot escapes
    #[test]
    fn refuses_dot_dot_escapes() {
        let tree = tree();
        assert_eq!(resolve_inside(&tree.root, "../outside/secret.txt"), None);
        assert_eq!(resolve_inside(&tree.root, "project/../../outside/secret.txt"), None);
    }

    /// refuses absolute paths outside the root
    #[test]
    fn refuses_absolute_paths_outside() {
        let tree = tree();
        assert_eq!(resolve_inside(&tree.root, text(&tree.outside.join("secret.txt"))), None);
    }

    /// refuses a symlinked file pointing outside
    #[test]
    fn refuses_a_linked_file_pointing_outside() {
        let tree = tree();
        assert_eq!(resolve_inside(&tree.root, "project/link-to-secret.txt"), None);
    }

    /// refuses a symlinked directory pointing outside
    #[test]
    fn refuses_a_linked_directory_pointing_outside() {
        let tree = tree();
        assert_eq!(resolve_inside(&tree.root, "link-to-outside-dir/secret.txt"), None);
    }

    /// allows a symlink that stays inside the root
    #[test]
    fn allows_a_link_that_stays_inside() {
        let tree = tree();
        assert_eq!(resolve_inside(&tree.root, "link-to-project/file.txt"), Some(tree.root.join("project/file.txt")));
    }

    /// returns null for a missing file
    #[test]
    fn gives_nothing_for_a_missing_file() {
        let tree = tree();
        assert_eq!(resolve_inside(&tree.root, "project/nope.txt"), None);
    }

    #[test]
    fn follows_links_as_node_does() {
        let tree = tree();
        // a relative link, a chain of links, a link with more path after it
        link("project", tree.root.join("relative"));
        link("relative", tree.root.join("chain"));
        assert_eq!(real_path(&tree.root.join("chain/file.txt")).unwrap(), tree.root.join("project/file.txt"));
        // a link to itself and a dangling one
        link("loop", tree.root.join("loop"));
        link("gone", tree.root.join("dangling"));
        for name in ["loop", "loop/x", "dangling", "project/file.txt/x"] {
            assert!(real_path(&tree.root.join(name)).is_err(), "{name}");
        }
        assert_eq!(resolve_inside(&tree.root, ""), Some(tree.root.clone()));
        assert_eq!(resolve_inside(&tree.root, "project\0"), None);
    }

    #[test]
    fn takes_the_verbatim_prefix_off_a_windows_link() {
        for (read, plain) in [(r"\\?\C:\code", Some(r"C:\code")), (r"\\?\UNC\host\share", Some(r"\\host\share")), (r"\\?\Volume{1}\x", None), (r"C:\code", None)] {
            assert_eq!(without_verbatim(read).as_deref(), plain, "{read}");
        }
    }

    #[test]
    fn takes_a_file_by_the_extension_of_what_it_leads_to() {
        let tree = tree();
        put(tree.root.join("page.HTML"), "x");
        made(tree.root.join("folder.html"));
        link(tree.root.join("project/file.txt"), tree.root.join("fake.html"));
        assert_eq!(resolve_file_with(&tree.root.join("page.HTML"), ".html"), Some(tree.root.join("page.HTML")));
        for name in ["fake.html", "folder.html", "gone.html"] {
            assert_eq!(resolve_file_with(&tree.root.join(name), ".html"), None, "{name}");
        }
    }

    #[test]
    fn takes_a_directory_named_in_the_settings() {
        let tree = tree();
        let home = text(&tree.root);
        assert_eq!(resolve_directory(" ~/project ", home), Some(tree.root.join("project")));
        assert_eq!(resolve_directory(text(&tree.outside), home), Some(tree.outside.clone()));
        for name in ["", "  ", "project", "~/project/file.txt", "~/gone"] {
            assert_eq!(resolve_directory(name, home), None, "{name:?}");
        }
    }

    /// accepts a directory under a root and a root itself
    #[test]
    fn accepts_a_directory_under_a_root() {
        let tree = tree();
        let project = tree.root.join("project");
        assert_eq!(allowed(&project, &[&tree.root], &tree.base), Some(project.clone()));
        assert_eq!(allowed(&tree.root, &[&tree.root], &tree.base), Some(tree.root.clone()));
    }

    /// refuses directories outside every root, including prefix siblings
    #[test]
    fn refuses_directories_outside_every_root() {
        let tree = tree();
        for folder in [&tree.outside, &tree.base.join("root-evil"), &tree.base] {
            assert_eq!(allowed(folder, &[&tree.root], &tree.base), None, "{folder:?}");
        }
    }

    /// refuses a symlink inside the root that leads outside
    #[test]
    fn refuses_a_linked_folder_that_leads_outside() {
        let tree = tree();
        assert_eq!(allowed(&tree.root.join("link-to-outside-dir"), &[&tree.root], &tree.base), None);
    }

    /// refuses relative paths, files and missing paths
    #[test]
    fn refuses_relative_paths_files_and_missing_paths() {
        let tree = tree();
        for folder in [PathBuf::from("project"), tree.root.join("project/file.txt"), tree.root.join("missing")] {
            assert_eq!(allowed(&folder, &[&tree.root], &tree.base), None, "{folder:?}");
        }
    }

    /// reads "~" as the home, the way the page shows paths, and nothing else starting with it
    #[test]
    fn reads_the_tilde_as_the_home() {
        let tree = tree();
        let read = |typed: &str| resolve_allowed_directory(typed, std::slice::from_ref(&tree.root), text(&tree.root));
        assert_eq!(read("~/project"), Some(tree.root.join("project")));
        assert_eq!(read("~"), Some(tree.root.clone()));
        assert_eq!(read("~project"), None);
        assert_eq!(read("~/../outside"), None);
    }

    /// ignores roots that do not exist
    #[test]
    fn ignores_roots_that_do_not_exist() {
        let tree = tree();
        let project = tree.root.join("project");
        assert_eq!(allowed(&project, &[&tree.base.join("ghost"), &tree.root], &tree.base), Some(project.clone()));
    }

    /// lists two levels of visible sub-folders, not the roots, skipping files, node_modules, hidden and "_" folders, and symlinks that leave the root
    #[test]
    fn lists_two_levels_of_visible_folders() {
        let tree = tree();
        for name in [".hidden", "_template", "project/mobile/deep", "project/node_modules"] {
            made(tree.root.join(name));
        }
        let listed = list_project_directories(&[tree.root.clone(), tree.base.join("ghost")], 1000);
        // the link to the project is offered as the project it leads to, once
        assert_eq!(listed, joined(&tree.root, &["project", "project/mobile"]));
        assert_eq!(list_project_directories(std::slice::from_ref(&tree.root), 1), joined(&tree.root, &["project"]));
    }

    /// does not look inside a project, nor offer linked worktrees, but keeps submodules
    #[test]
    fn does_not_look_inside_a_project() {
        let (_folder, lists) = temporary();
        made(lists.join("app/.git"));
        made(lists.join("app/src"));
        put(lists.join("app-feature/.git"), &format!("gitdir: {}\n", lists.join("app/.git/worktrees/app-feature").display()));
        made(lists.join("group/web"));
        put(lists.join("group/web-fix/.git"), "gitdir: /repos/web.git/worktrees/web-fix\n");
        put(lists.join("group/vendored/.git"), "gitdir: ../../app/.git/modules/vendored\n");
        let mut found = listed(&lists);
        found.sort();
        assert_eq!(found, joined(&lists, &["app", "group", "group/vendored", "group/web"]));
    }

    /// recognizes .NET, compose and CMake projects without listing their build folders
    #[test]
    fn recognizes_more_project_markers() {
        let (_folder, lists) = temporary();
        for (folder, marker) in [("dotnet", "App.csproj"), ("stack", "compose.yaml"), ("native", "CMakeLists.txt")] {
            made(lists.join(folder).join("src"));
            put(lists.join(folder).join(marker), "");
        }
        made(lists.join("dotnet/bin"));
        made(lists.join("dotnet/obj"));
        assert_eq!(listed(&lists), joined(&lists, &["dotnet", "native", "stack"]));
    }

    /// keeps the sub-projects of a solution, but not its build folders
    #[test]
    fn keeps_the_sub_projects_of_a_solution() {
        let (_folder, lists) = temporary();
        made(lists.join("Mod/docs"));
        made(lists.join("Mod/dist"));
        for file in ["Mod/Mod.sln", "Mod/QuickMend/QuickMend.csproj", "Mod/TalentTree/TalentTree.csproj"] {
            put(lists.join(file), "");
        }
        assert_eq!(listed(&lists), joined(&lists, &["Mod", "Mod/QuickMend", "Mod/TalentTree"]));
    }

    /// never offers build or dependency folders
    #[test]
    fn never_offers_build_folders() {
        let (_folder, lists) = temporary();
        for name in ["bin", "obj", "dist", "build", "out", "target", "packages", "venv", "__pycache__", "api"] {
            made(lists.join("group").join(name));
        }
        assert_eq!(listed(&lists), joined(&lists, &["group", "group/api"]));
    }

    /// offers a build-named folder that is a project, but not one without markers
    #[test]
    fn offers_a_build_named_project() {
        let (_folder, lists) = temporary();
        put(lists.join("build/package.json"), "{}");
        made(lists.join("bin"));
        assert_eq!(listed(&lists), joined(&lists, &["build"]));
    }
}
