//! What every agent of a project knows of the user, whoever wrote it: their rules (CLAUDE.md, AGENTS.md, GEMINI.md) and
//! the notes the agents take. One folder of notes per project: Claude Code's when it has one, else Snowkite's own, which
//! Claude Code is then told to use.

use std::cmp::Reverse;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::{fs, io};

use shared::accounts::providers::base_of;
use shared::lists::paths::expand_home_path;
use shared::lists::search::fold_query;
use shared::types::{MemoryNote, Num, TriggerRestrict};

use super::conversations::project_memory;
use crate::base::json::{self, Value};
use crate::base::stored_file::write_whole;
use crate::base::text;
use crate::files::guard::paths::real_path;

const INDEX: &str = "MEMORY.md";
/// What Claude Code itself reads of the index at the start of a conversation.
const MAX_INDEX_LINES: usize = 200;
const MAX_INDEX: usize = 25_000;
const MAX_RULES: usize = 60_000;
pub const MAX_NOTE: i64 = 40_000;
const MAX_NAME: usize = 80;
const MAX_FOUND: usize = 8;
const MAX_LINE: i64 = 240;

/// Where the rules and the notes are looked for.
pub struct Places<'a> {
    /// the config folder of the session's Claude account
    pub config: &'a Path,
    pub home: &'a Path,
    /// Snowkite's own notes, a folder per project
    pub own: &'a Path,
}

#[derive(Debug, Clone, PartialEq)]
pub struct RuleFile {
    pub path: PathBuf,
    pub text: String,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct SharedMemory {
    /// those the agent does not read by itself
    pub rules: Vec<RuleFile>,
    /// one line per note; "" without notes
    pub index: String,
    /// the index goes on past `index`
    pub cut: bool,
    /// where the notes are or will be; None for a trigger that starts without them
    pub notes: Option<PathBuf>,
}

/// What a session of `cwd` on the agent `reader` ("claude" or another) shares with the others.
pub fn shared_memory(places: &Places<'_>, cwd: &Path, reader: &str, restrict: Option<&TriggerRestrict>) -> SharedMemory {
    let rules = rule_files(places, cwd, reader, restrict.map_or(&[], |restrict| &restrict.claude_md));
    let notes = if restrict.is_some_and(|restrict| restrict.auto_memory_off) { None } else { Some(notes_folder(places, cwd)) };
    let (index, cut) = notes.as_deref().map(index_of).unwrap_or_default();
    SharedMemory { rules, index, cut, notes }
}

fn read(file: &Path) -> Option<String> {
    let text = String::from_utf8_lossy(&fs::read(file).ok()?).into_owned();
    Some(text::trim(&text).to_owned()).filter(|text| !text.is_empty())
}

/// Whose rules a file holds.
#[derive(Clone, Copy, PartialEq)]
enum Written {
    Claude,
    /// AGENTS.md, which the agents but Claude Code read in a project
    Agents,
    Codex,
    Gemini,
}

impl Written {
    fn read_by(self, agent: &str) -> bool {
        match self {
            Self::Claude => agent == "claude",
            Self::Agents => agent != "claude",
            Self::Codex => agent == "codex",
            Self::Gemini => agent == "gemini",
        }
    }
}

/// The rules `reader` does not read by itself: the user's own first, then those of the folders from the outermost to
/// `cwd`. What it reads already under another name (a link, a copy, an "@AGENTS.md") is left out.
fn rule_files(places: &Places<'_>, cwd: &Path, reader: &str, left_out: &[String]) -> Vec<RuleFile> {
    let home = places.home;
    let mut files = vec![
        (Written::Claude, places.config.join("CLAUDE.md")),
        (Written::Codex, home.join(".codex").join("AGENTS.md")),
        (Written::Gemini, home.join(".gemini").join("GEMINI.md")),
    ];
    let folders: Vec<&Path> = cwd.ancestors().collect();
    for folder in folders.into_iter().rev() {
        files.push((Written::Claude, folder.join("CLAUDE.md")));
        if folder != home {
            files.push((Written::Claude, folder.join(".claude").join("CLAUDE.md")));
        }
        files.push((Written::Claude, folder.join("CLAUDE.local.md")));
        files.push((Written::Agents, folder.join("AGENTS.md")));
        files.push((Written::Gemini, folder.join("GEMINI.md")));
    }
    let agent = base_of(reader);
    let mut seen = HashSet::new();
    let mut imported = HashSet::new();
    let mut others = Vec::new();
    for (written, path) in files {
        let Ok(real) = real_path(&path) else { continue };
        let Some(text) = read(&real) else { continue };
        if written.read_by(&agent) {
            let folder = path.parent().unwrap_or(Path::new(""));
            imported.extend(text.split_whitespace().filter_map(|word| word.strip_prefix('@')).filter_map(|named| real_path(&folder.join(named)).ok()));
            seen.insert(text);
        } else if !is_left_out(&path, &real, left_out) && !text.lines().all(|line| line.starts_with('@') || line.is_empty()) {
            others.push((path, real, text));
        }
    }
    let mut room = MAX_RULES;
    let mut rules = Vec::new();
    for (path, real, text) in others {
        if room == 0 || imported.contains(&real) || !seen.insert(text.clone()) {
            continue;
        }
        let kept = text::slice(&text, 0, Some(room as i64));
        room -= text::len(&kept);
        rules.push(RuleFile { path, text: kept });
    }
    rules
}

/// Whether a trigger starts without that file: named by its path, or by a pattern, which then leaves every file out
/// rather than give one it meant to refuse.
fn is_left_out(path: &Path, real: &Path, left_out: &[String]) -> bool {
    // the "?" of a full Windows path (\\?\C:\...) is no pattern
    left_out
        .iter()
        .any(|entry| entry.trim_start_matches(r"\\?\").contains(['*', '?', '[', '{']) || Path::new(entry) == path || real_path(Path::new(entry)).is_ok_and(|entry| entry == real))
}

/// The one folder of the notes of `cwd`'s project. Snowkite's own once it holds a note, so that a memory Claude Code makes
/// later, outside Snowkite, never hides them.
pub fn notes_folder(places: &Places<'_>, cwd: &Path) -> PathBuf {
    let own = project_memory(places.own, cwd);
    if notes_of(&own).is_empty()
        && let Some(of_claude) = claude_notes(places, cwd)
    {
        return of_claude;
    }
    own
}

/// Where Claude Code keeps the notes it takes in `cwd`, when it has some: the folder the user chose, else the project's.
fn claude_notes(places: &Places<'_>, cwd: &Path) -> Option<PathBuf> {
    let settings = fs::read(places.config.join("settings.json")).ok().and_then(|bytes| json::parse(&String::from_utf8_lossy(&bytes))).unwrap_or_default();
    if settings["autoMemoryEnabled"] == Value::Bool(false) {
        return None;
    }
    let folder = match settings["autoMemoryDirectory"].as_str().filter(|folder| !folder.is_empty()) {
        Some(chosen) => PathBuf::from(expand_home_path(chosen, &places.home.to_string_lossy())),
        None => project_memory(&places.config.join("projects"), cwd),
    };
    real_path(&folder).ok().filter(|folder| folder.is_dir())
}

/// The notes a session reads and writes.
#[derive(Debug, Clone, PartialEq)]
pub struct SharedNotes {
    pub folder: PathBuf,
    /// where those replaced are kept
    pub before: PathBuf,
}

/// A note an agent takes.
pub struct NewNote<'a> {
    /// its file's name, without ".md"
    pub name: &'a str,
    pub title: &'a str,
    /// one line: when to read it
    pub description: &'a str,
    pub content: &'a str,
    /// the id of the agent that writes it, and the day
    pub agent: &'a str,
    pub day: &'a str,
}

#[derive(Debug, PartialEq)]
pub enum NotSaved {
    Name,
    Empty,
    TooLong,
    /// a note has that name, and the agent did not say it replaces it
    Exists,
    Disk(String),
}

/// Writes a note and its line of the index. The one it replaces is kept in `before`.
pub fn save_note(folder: &Path, before: &Path, note: &NewNote<'_>, replace: bool) -> Result<(), NotSaved> {
    let name = note.name.strip_suffix(".md").unwrap_or(note.name);
    if name.is_empty() || name.len() > MAX_NAME || name.eq_ignore_ascii_case("memory") || !name.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_')) {
        return Err(NotSaved::Name);
    }
    let one_line = |text: &str| text::slice(&text.split_whitespace().collect::<Vec<_>>().join(" "), 0, Some(MAX_LINE));
    let (title, description, content) = (one_line(note.title).replace(['[', ']'], ""), one_line(note.description), text::trim(note.content));
    if title.is_empty() || description.is_empty() || content.is_empty() {
        return Err(NotSaved::Empty);
    }
    if text::len(content) as i64 > MAX_NOTE {
        return Err(NotSaved::TooLong);
    }
    let disk = |error: io::Error| NotSaved::Disk(error.to_string());
    let folder = &real_path(folder).unwrap_or_else(|_| folder.to_owned());
    let file = folder.join(format!("{name}.md"));
    if fs::symlink_metadata(&file).is_ok() {
        // a link leads to a file that is not a note
        let old = inside(folder, &format!("{name}.md")).ok_or(NotSaved::Name)?;
        if !replace {
            return Err(NotSaved::Exists);
        }
        keep_before(&old, before).map_err(disk)?;
    }
    let index = whole_index(folder);
    let said = Value::from(description.as_str());
    let whole = format!("---\nname: {name}\ndescription: {said}\nmetadata:\n  agent: {}\n  updated: {}\n---\n\n{content}\n", note.agent, note.day);
    write_whole(&file, &whole).map_err(disk)?;
    let (link, line) = (format!("]({name}.md)"), format!("- [{title}]({name}.md): {description}"));
    let mut lines: Vec<&str> = index.lines().collect();
    match lines.iter().position(|line| line.contains(&link)) {
        Some(at) => lines[at] = &line,
        None => lines.push(&line),
    }
    write_whole(&folder.join(INDEX), &format!("{}\n", lines.join("\n"))).map_err(disk)
}

/// Copies a note as it is into `before`, under its name and when it was written.
fn keep_before(file: &Path, before: &Path) -> io::Result<()> {
    let name = file.file_stem().unwrap_or_default().to_string_lossy();
    write_whole(&before.join(format!("{name}.{}.md", written_at(file))), &fs::read_to_string(file)?)
}

fn written_at(file: &Path) -> u128 {
    let at = fs::metadata(file).and_then(|known| known.modified()).ok();
    at.and_then(|at| at.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |at| at.as_millis())
}

/// The notes as the user sees them, the latest first: the title and the line the index gives each.
pub fn listed_notes(folder: &Path) -> Vec<MemoryNote> {
    let index = read(&folder.join(INDEX)).unwrap_or_default();
    let mut listed: Vec<MemoryNote> = notes_of(folder)
        .into_iter()
        .map(|note| {
            let link = format!("]({})", note.name);
            let named = index.lines().find_map(|line| line.split_once(&link));
            let title = named.and_then(|(before, _)| before.split_once('[')).map_or(note.name.trim_end_matches(".md"), |(_, title)| title);
            let said = named.map_or("", |(_, after)| after.trim_start_matches([' ', '-', '—', '–', ':']));
            MemoryNote {
                title: title.to_owned(),
                description: if said.is_empty() { note.description() } else { said }.to_owned(),
                agent: note.agent().to_owned(),
                at: Num(written_at(&folder.join(&note.name)) as f64),
                name: note.name,
            }
        })
        .collect();
    listed.sort_by(|a, b| b.at.0.total_cmp(&a.at.0));
    listed
}

/// What a note says, without its front matter.
pub fn note_body(folder: &Path, name: &str) -> Option<String> {
    let text = read(&inside(folder, name)?)?;
    Some(text::trim(Note { name: String::new(), text }.parts().1).to_owned())
}

/// Puts the user's words in place of a note's, its front matter kept.
pub fn correct_note(folder: &Path, before: &Path, name: &str, body: &str) -> io::Result<()> {
    let file = inside(folder, name).filter(|_| name != INDEX).ok_or(io::ErrorKind::NotFound)?;
    let text = fs::read_to_string(&file)?;
    let head = text.strip_prefix("---").and_then(|rest| rest.split_once("\n---")).map_or(String::new(), |(front, _)| format!("---{front}\n---\n\n"));
    keep_before(&file, before)?;
    write_whole(&file, &format!("{head}{}\n", text::trim(body)))
}

/// Takes a note out, and its line of the index: it stays in `before`.
pub fn remove_note(folder: &Path, before: &Path, name: &str) -> io::Result<()> {
    let file = inside(folder, name).filter(|_| name != INDEX).ok_or(io::ErrorKind::NotFound)?;
    keep_before(&file, before)?;
    let link = format!("]({name})");
    if let Ok(index) = fs::read_to_string(folder.join(INDEX)) {
        let left: String = index.lines().filter(|line| !line.contains(&link)).map(|line| format!("{line}\n")).collect();
        write_whole(&folder.join(INDEX), &left)?;
    }
    fs::remove_file(file)
}

fn whole_index(folder: &Path) -> String {
    read(&folder.join(INDEX)).unwrap_or_else(|| notes_of(folder).iter().map(Note::line).collect::<Vec<_>>().join("\n"))
}

/// The start of the index, and whether it goes on; without one, the names of the notes.
fn index_of(folder: &Path) -> (String, bool) {
    let whole = whole_index(folder);
    let mut kept = String::new();
    for (at, line) in whole.lines().enumerate() {
        if at == MAX_INDEX_LINES || kept.len() + line.len() > MAX_INDEX {
            return (kept, true);
        }
        if at > 0 {
            kept.push('\n');
        }
        kept.push_str(line);
    }
    (kept, false)
}

struct Note {
    name: String,
    text: String,
}

impl Note {
    /// Its front matter and what follows.
    fn parts(&self) -> (&str, &str) {
        self.text.strip_prefix("---").and_then(|rest| rest.split_once("\n---")).unwrap_or(("", &self.text))
    }

    fn description(&self) -> &str {
        self.parts().0.lines().find_map(|line| line.strip_prefix("description:")).map_or("", text::trim).trim_matches('"')
    }

    /// Who signed it: Claude Code's own tools sign nothing.
    fn agent(&self) -> &str {
        self.parts().0.lines().find_map(|line| line.trim_start().strip_prefix("agent:")).map_or("claude", text::trim)
    }

    fn line(&self) -> String {
        let said = self.description();
        let link = format!("- [{0}]({0}.md)", self.name.trim_end_matches(".md"));
        if said.is_empty() { link } else { format!("{link}: {}", text::slice(said, 0, Some(MAX_LINE))) }
    }

    /// The first line among those that hold the most of the words.
    fn best_line(&self, words: &HashSet<&str>) -> Option<&str> {
        let mut best = (0, None);
        for line in self.parts().1.lines() {
            let folded = fold_query(line);
            let held = words.iter().filter(|word| folded.contains(**word)).count();
            if held > best.0 {
                best = (held, Some(text::trim(line)));
            }
        }
        best.1
    }
}

/// The notes of a folder by name, without the index; a link out of the folder is not one.
fn notes_of(folder: &Path) -> Vec<Note> {
    let mut names: Vec<String> = fs::read_dir(folder).into_iter().flatten().flatten().map(|entry| entry.file_name().to_string_lossy().into_owned()).collect();
    names.retain(|name| name.ends_with(".md") && name != INDEX);
    names.sort();
    names.into_iter().filter_map(|name| Some(Note { text: read(&inside(folder, &name)?)?, name })).collect()
}

/// A name a page may give: a file of the folder, nothing else.
pub fn is_note_file(name: &str) -> bool {
    name.len() <= 255 && name.ends_with(".md") && name != INDEX && !name.starts_with('.') && !name.contains(['/', '\\', '\0'])
}

fn inside(folder: &Path, name: &str) -> Option<PathBuf> {
    let folder = real_path(folder).ok()?;
    real_path(&folder.join(name)).ok().filter(|file| file.parent() == Some(&folder) && file.is_file())
}

/// A note by its file's name, with or without ".md"; the index is one. None when there is no such note.
pub fn read_note(folder: &Path, name: &str) -> Option<String> {
    let name = text::trim(name);
    if name.contains(['/', '\\']) {
        return None;
    }
    let name = if name.ends_with(".md") { name.to_owned() } else { format!("{name}.md") };
    read(&inside(folder, &name)?).map(|note| text::slice(&note, 0, Some(MAX_NOTE)))
}

/// The notes that hold the most of the words asked, each with its description and the line that says the most.
pub fn search_notes(folder: &Path, query: &str) -> Vec<String> {
    let asked = fold_query(query);
    let words: HashSet<&str> = asked.split(|c: char| !c.is_alphanumeric()).filter(|word| word.chars().count() > 2).collect();
    let score = |note: &Note| {
        let (head, whole) = (fold_query(&format!("{} {}", note.name, note.description())), fold_query(&note.text));
        words.iter().map(|word| usize::from(whole.contains(word)) * 2 + usize::from(head.contains(word))).sum::<usize>()
    };
    let mut found: Vec<(usize, Note)> = notes_of(folder).into_iter().map(|note| (score(&note), note)).filter(|(score, _)| *score > 0).collect();
    found.sort_by_key(|(score, _)| Reverse(*score));
    found.truncate(MAX_FOUND);
    let shown = |note: &Note| match note.best_line(&words) {
        Some(line) => format!("{}\n  {}", note.line(), text::slice(line, 0, Some(MAX_LINE))),
        None => note.line(),
    };
    found.iter().map(|(_, note)| shown(note)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    struct World {
        _dir: tempfile::TempDir,
        root: PathBuf,
    }

    impl World {
        fn new() -> Self {
            let dir = tempfile::TempDir::new().unwrap();
            let root = dir.path().canonicalize().unwrap();
            fs::create_dir_all(root.join("work/app")).unwrap();
            Self { _dir: dir, root }
        }

        fn write(&self, file: &str, text: &str) -> PathBuf {
            let file = self.root.join(file);
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            fs::write(&file, text).unwrap();
            file
        }

        /// The folder of the notes of work/app under `projects`.
        fn notes(&self, projects: &str) -> PathBuf {
            project_memory(&self.root.join(projects), &self.root.join("work/app"))
        }

        /// A note Claude Code took.
        fn note(&self, name: &str, text: &str) {
            let folder = self.notes("config/projects");
            fs::create_dir_all(&folder).unwrap();
            fs::write(folder.join(name), text).unwrap();
        }

        fn given(&self, reader: &str, restrict: Option<&TriggerRestrict>) -> SharedMemory {
            let (config, own) = (self.root.join("config"), self.root.join("own"));
            shared_memory(&Places { config: &config, home: &self.root, own: &own }, &self.root.join("work/app"), reader, restrict)
        }

        fn told(&self, reader: &str) -> Vec<String> {
            self.given(reader, None).rules.into_iter().map(|rule| rule.text).collect()
        }

        fn save(&self, name: &str, content: &str, replace: bool) -> Result<(), NotSaved> {
            let note = NewNote { name, title: "Stop [a] program", description: "By its\nPID", content, agent: "codex", day: "2027-01-02" };
            save_note(&self.given("codex", None).notes.unwrap(), &self.root.join("before"), &note, replace)
        }
    }

    fn without(claude_md: &[&str]) -> TriggerRestrict {
        TriggerRestrict {
            plugins: Vec::new(),
            mcp_servers: Vec::new(),
            claude_md: claude_md.iter().map(|&entry| entry.to_owned()).collect(),
            skills: Vec::new(),
            auto_memory_off: true,
            tools: Vec::new(),
        }
    }

    #[test]
    fn gives_each_agent_the_rules_it_does_not_read_by_itself() {
        let world = World::new();
        assert!(world.told("codex").is_empty());
        world.write("config/CLAUDE.md", "Speak French.\n");
        world.write(".codex/AGENTS.md", "Short answers.");
        world.write("work/CLAUDE.md", "Work rules.");
        world.write("work/app/AGENTS.md", "App rules.");
        world.write("work/app/GEMINI.md", "Look at the pictures.");
        assert_eq!(world.told("claude"), ["Short answers.", "App rules.", "Look at the pictures."]);
        assert_eq!(world.told("codex"), ["Speak French.", "Work rules.", "Look at the pictures."]);
        assert_eq!(world.told("gemini"), ["Speak French.", "Short answers.", "Work rules."]);
        assert_eq!(world.told("kimi"), ["Speak French.", "Short answers.", "Work rules.", "Look at the pictures."]);
    }

    #[test]
    fn never_gives_twice_what_an_agent_reads_under_another_name() {
        let world = World::new();
        world.write("work/app/AGENTS.md", "App rules.");
        world.write("work/app/CLAUDE.md", "@AGENTS.md\n");
        assert!(world.told("claude").is_empty(), "imported");
        assert!(world.told("codex").is_empty(), "nothing but an import");
        world.write("work/app/CLAUDE.md", "App rules.");
        assert!(world.told("claude").is_empty() && world.told("codex").is_empty(), "a copy");
    }

    #[test]
    fn leaves_out_what_a_trigger_starts_without() {
        let world = World::new();
        world.write("config/CLAUDE.md", "Speak French.");
        let app = world.write("work/app/CLAUDE.md", "App rules.");
        world.note("MEMORY.md", "- a line");
        let memory = world.given("codex", Some(&without(&[app.to_str().unwrap()])));
        assert_eq!((memory.rules.len(), memory.rules[0].text.as_str(), memory.notes, memory.index), (1, "Speak French.", None, String::new()));
        assert!(world.given("codex", Some(&without(&["**/CLAUDE.md"]))).rules.is_empty());
    }

    #[test]
    fn keeps_one_folder_of_notes_for_every_agent() {
        let world = World::new();
        assert_eq!(world.given("claude", None).notes, Some(world.notes("own")), "Snowkite's own, without a note of Claude's");
        world.note("MEMORY.md", "- of the project");
        for reader in ["claude", "codex", "gemini"] {
            let memory = world.given(reader, None);
            assert_eq!((memory.index.as_str(), memory.notes), ("- of the project", Some(world.notes("config/projects"))), "{reader}");
        }
        world.write("mine/MEMORY.md", "- mine");
        world.write("config/settings.json", r#"{ "autoMemoryDirectory": "~/mine" }"#);
        assert_eq!(world.given("codex", None).index, "- mine");
        world.write("config/settings.json", r#"{ "autoMemoryEnabled": false }"#);
        assert_eq!(world.given("codex", None).notes, Some(world.notes("own")));
    }

    #[test]
    fn its_own_notes_stay_when_claude_code_makes_a_memory_later() {
        let world = World::new();
        world.save("stop", "Never pkill.", false).unwrap();
        world.note("MEMORY.md", "- later");
        assert_eq!(world.given("claude", None).notes, Some(world.notes("own")));
    }

    #[test]
    fn saves_a_signed_note_and_its_line() {
        let world = World::new();
        world.note("MEMORY.md", "- [Other](other.md)");
        world.save("stop-programs", "Never pkill.", false).unwrap();
        let memory = world.given("gemini", None);
        assert_eq!(memory.index, "- [Other](other.md)\n- [Stop a program](stop-programs.md): By its PID");
        let kept = read_note(&memory.notes.clone().unwrap(), "stop-programs").unwrap();
        assert_eq!(kept, "---\nname: stop-programs\ndescription: \"By its PID\"\nmetadata:\n  agent: codex\n  updated: 2027-01-02\n---\n\nNever pkill.");
        assert_eq!(world.save("stop-programs", "By its port.", false), Err(NotSaved::Exists));
        world.save("stop-programs", "By its port.", true).unwrap();
        assert_eq!(world.given("gemini", None).index, memory.index, "one line");
        let before: Vec<_> = fs::read_dir(world.root.join("before")).unwrap().flatten().collect();
        assert!(before.len() == 1 && fs::read_to_string(before[0].path()).unwrap().contains("Never pkill."), "the one replaced is kept");
    }

    #[test]
    fn the_user_sees_corrects_and_deletes_a_note() {
        let world = World::new();
        world.note("old.md", "Of Claude.");
        world.note("MEMORY.md", "# Notes\n- [Old one](old.md) — kept for later");
        world.save("stop", "Never pkill.", false).unwrap();
        let (folder, before) = (world.notes("config/projects"), world.root.join("before"));
        let seen: std::collections::BTreeMap<String, (String, String, String)> =
            listed_notes(&folder).into_iter().map(|note| (note.name, (note.title, note.description, note.agent))).collect();
        assert_eq!(seen["old.md"], ("Old one".to_owned(), "kept for later".to_owned(), "claude".to_owned()));
        assert_eq!(seen["stop.md"], ("Stop a program".to_owned(), "By its PID".to_owned(), "codex".to_owned()));
        assert_eq!(note_body(&folder, "stop.md").unwrap(), "Never pkill.");

        correct_note(&folder, &before, "stop.md", "Never kill.\n").unwrap();
        assert_eq!(note_body(&folder, "stop.md").unwrap(), "Never kill.");
        assert!(read_note(&folder, "stop").unwrap().contains("agent: codex"), "still signed");
        remove_note(&folder, &before, "stop.md").unwrap();
        assert_eq!(fs::read_to_string(folder.join("MEMORY.md")).unwrap(), "# Notes\n- [Old one](old.md) — kept for later\n");
        assert_eq!(listed_notes(&folder).len(), 1);
        assert!(fs::read_dir(&before).unwrap().count() >= 1, "what was there is kept");
        for name in ["MEMORY.md", "../secret.md", "nope.md"] {
            assert!(remove_note(&folder, &before, name).is_err() && correct_note(&folder, &before, name, "x").is_err(), "{name}");
        }
    }

    #[test]
    fn a_first_index_lists_the_notes_there_were() {
        let world = World::new();
        world.note("old.md", "Old.");
        world.save("new", "New.", false).unwrap();
        assert_eq!(world.given("codex", None).index, "- [old](old.md)\n- [Stop a program](new.md): By its PID");
    }

    #[test]
    fn refuses_a_name_that_is_not_one_and_a_note_that_says_nothing() {
        let world = World::new();
        for name in ["", "../out", "a/b", "MEMORY", "memory.md", "é", ".hidden"] {
            assert_eq!(world.save(name, "x", true), Err(NotSaved::Name), "{name}");
        }
        assert_eq!(world.save("a", " \n", false), Err(NotSaved::Empty));
        assert_eq!(world.save("a", &"x".repeat(MAX_NOTE as usize + 1), false), Err(NotSaved::TooLong));
        assert!(!world.notes("own").exists());
    }

    #[test]
    fn cuts_a_long_index_and_lists_the_notes_without_one() {
        let world = World::new();
        world.note("stop.md", "---\nname: stop\ndescription: \"By its PID\"\n---\nNever pkill.");
        assert_eq!(world.given("codex", None).index, "- [stop](stop.md): By its PID");
        world.note("MEMORY.md", &vec!["- a line"; 300].join("\n"));
        let memory = world.given("codex", None);
        assert_eq!((memory.index.lines().count(), memory.cut), (MAX_INDEX_LINES, true));
    }

    #[cfg(unix)]
    #[test]
    fn reads_writes_and_finds_in_the_folder_only() {
        let world = World::new();
        let secret = world.write("secret.md", "a secret PID");
        world.note("stop.md", "---\ndescription: Arrêter un programme\n---\nIntro.\nToujours par son PID, jamais pkill.");
        world.note("other.md", "Rien à voir.");
        world.note("MEMORY.md", "- PID");
        let notes = world.given("codex", None).notes.unwrap();
        std::os::unix::fs::symlink(&secret, notes.join("out.md")).unwrap();
        for name in ["stop", "stop.md"] {
            assert!(read_note(&notes, name).unwrap().contains("jamais pkill"));
        }
        for name in ["out", "../../../../secret", "nope", ""] {
            assert_eq!(read_note(&notes, name), None, "{name}");
        }
        assert_eq!(world.save("out", "x", true), Err(NotSaved::Name));
        assert_eq!(fs::read_to_string(secret).unwrap(), "a secret PID");
        assert_eq!(search_notes(&notes, "ARRETER par PID"), ["- [stop](stop.md): Arrêter un programme\n  Toujours par son PID, jamais pkill."]);
        assert!(search_notes(&notes, "licorne").is_empty());
    }
}
