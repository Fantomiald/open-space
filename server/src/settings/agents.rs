//! The agents library: the presets Atrium ships, as the user changed them, and the user's own (server/agents.ts).

use std::io;
use std::path::PathBuf;

use ring::rand::{SecureRandom, SystemRandom};
use serde_json::{Value, json};
use shared::accounts::agents::{MAX_AGENTS, PRESETS, is_preset, library_of, parse_agent, preset_agents, without_first_name};

use super::crew::{LegacyAgent, read_stored_object};
use crate::base::json::{self, as_json};
use crate::base::stored_file::write_whole;
use crate::i18n::st;
use shared::types::{Agent, LibraryAgent, PresetWord, PresetWords, Record};

/// An agent shown under another name than before.
#[derive(Debug, Clone, PartialEq)]
pub struct Renamed {
    pub from: String,
    pub to: String,
}

/// Each preset's words, in the language of the settings.
fn preset_words() -> PresetWords {
    let words = &st().agents.presets;
    let roles = [
        ("developer", words.developer.role),
        ("code-reviewer", words.code_reviewer.role),
        ("qa-tester", words.qa_tester.role),
        ("designer", words.designer.role),
        ("copywriter", words.copywriter.role),
        ("seo", words.seo.role),
        ("marketing", words.marketing.role),
        ("research", words.research.role),
    ];
    roles.into_iter().map(|(id, role)| (id.to_owned(), PresetWord { role: role.to_owned() })).collect()
}

fn new_id() -> String {
    let mut bytes = [0; 6];
    SystemRandom::new().fill(&mut bytes).expect("the system gives random bytes");
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

pub struct Agents {
    saved: Vec<Agent>,
    file: PathBuf,
    pub renamed: Record<Renamed>,
}

impl Agents {
    pub fn new(file: PathBuf) -> Self {
        Self { saved: Vec::new(), file, renamed: Record::default() }
    }

    /// Err: the new names could not be saved, the agents are read all the same.
    pub fn load(&mut self) -> io::Result<()> {
        if let Some(raw) = read_stored_object(&self.file) {
            self.saved.clear();
            for mut agent in json::as_array(&raw["agents"]).iter().filter_map(parse_agent) {
                if self.saved.iter().any(|each| each.id == agent.id) {
                    continue;
                }
                let before = agent.name.clone();
                agent = without_first_name(agent);
                if agent.name != before {
                    self.renamed.insert(agent.id.clone(), Renamed { from: before, to: agent.name.clone() });
                }
                self.saved.push(agent);
            }
        }
        let presets = preset_agents(&preset_words());
        for preset in PRESETS {
            if self.renamed.get(preset.id).is_some() || self.saved.iter().any(|each| each.id == preset.id) {
                continue;
            }
            let to = presets.iter().find(|each| each.id == preset.id).map(|each| each.name.as_str()).unwrap_or_default();
            if !to.is_empty() && to != preset.former_name {
                self.renamed.insert(preset.id.to_owned(), Renamed { from: preset.former_name.to_owned(), to: to.to_owned() });
            }
        }
        if self.saved.iter().any(|each| self.renamed.get(&each.id).is_some()) {
            self.store()?;
        }
        Ok(())
    }

    pub fn list(&self) -> Vec<LibraryAgent> {
        library_of(&preset_agents(&preset_words()), &self.saved)
    }

    pub fn get(&self, id: &str) -> Option<LibraryAgent> {
        self.list().into_iter().find(|agent| agent.agent.id == id)
    }

    /// Ok(false): the user has as many agents of their own as there can be.
    pub fn save(&mut self, agent: Agent) -> io::Result<bool> {
        let index = self.saved.iter().position(|each| each.id == agent.id);
        let preset = preset_agents(&preset_words()).into_iter().find(|each| each.id == agent.id);
        match index {
            // a preset changed back: no change to keep
            _ if preset.as_ref() == Some(&agent) => {
                if let Some(index) = index {
                    self.saved.remove(index);
                }
            }
            Some(index) => self.saved[index] = agent,
            None if preset.is_none() && self.saved.iter().filter(|each| !is_preset(&each.id)).count() >= MAX_AGENTS => return Ok(false),
            None => self.saved.push(agent),
        }
        self.store()?;
        Ok(true)
    }

    /// A new agent of the user's, its id made here.
    pub fn create(&mut self, fields: Agent) -> io::Result<Option<LibraryAgent>> {
        let id = new_id();
        Ok(if self.save(Agent { id: id.clone(), ..fields })? { self.get(&id) } else { None })
    }

    /// Forgets an agent of the user's own.
    pub fn remove(&mut self, id: &str) -> io::Result<()> {
        if is_preset(id) { Ok(()) } else { self.forget(id) }
    }

    /// Puts a preset back as it was shipped.
    pub fn reset(&mut self, id: &str) -> io::Result<()> {
        if is_preset(id) { self.forget(id) } else { Ok(()) }
    }

    fn forget(&mut self, id: &str) -> io::Result<()> {
        if !self.saved.iter().any(|each| each.id == id) {
            return Ok(());
        }
        self.saved.retain(|each| each.id != id);
        self.store()
    }

    /// The agents of an old crew, now of the library: their new ids by name.
    pub fn adopt(&mut self, legacy: &[LegacyAgent]) -> io::Result<Record<String>> {
        let mut ids = Record::default();
        for LegacyAgent { name, agent } in legacy {
            let id = new_id();
            let mut fields = as_json(agent).clone();
            fields.insert("id".into(), Value::String(id.clone()));
            fields.insert("name".into(), Value::String(name.clone()));
            if let Some(parsed) = parse_agent(&Value::Object(fields)) {
                self.saved.push(parsed);
                ids.insert(name.clone(), id);
            }
        }
        if !ids.is_empty() {
            self.store()?;
        }
        Ok(ids)
    }

    fn store(&self) -> io::Result<()> {
        write_whole(&self.file, &json::stringify_pretty(&json!({ "agents": self.saved })))
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;
    use crate::settings::crew::Crew;
    use shared::accounts::agents::{PRESETS, library_of, parse_agent, preset_agents, without_first_name};
    use shared::types::OrEmpty;

    fn folder() -> tempfile::TempDir {
        tempfile::tempdir().unwrap()
    }

    fn loaded(file: &std::path::Path) -> Agents {
        let mut agents = Agents::new(file.to_owned());
        agents.load().unwrap();
        agents
    }

    fn of(id: &str, name: &str, role: &str) -> Agent {
        Agent { id: id.into(), name: name.into(), role: role.into(), prompt: String::new(), model: String::new(), effort: OrEmpty(None), skills: Vec::new() }
    }

    /// comes with eight agents, each named after its role
    #[test]
    fn comes_with_eight_agents() {
        let presets = preset_agents(&preset_words());
        assert_eq!(presets.len(), 8);
        assert!(presets.iter().all(|each| !each.role.is_empty() && each.name == each.role && each.prompt.len() > 200 && each.model.is_empty() && each.skills.is_empty()));
    }

    /// reads an agent strictly
    #[test]
    fn reads_an_agent_strictly() {
        let raw = json!({ "id": "abc123", "name": " Momo ", "role": "Dev", "prompt": "x", "model": "bad model!", "effort": "nope", "skills": ["/kit:design", "bad skill!", "kit:design"], "look": { "skin": "red" } });
        assert_eq!(
            serde_json::to_value(parse_agent(&raw).unwrap()).unwrap(),
            json!({ "id": "abc123", "name": "Momo", "role": "Dev", "prompt": "x", "model": "", "effort": "", "skills": ["kit:design"] }),
            "a look kept from before is left out"
        );
        assert_eq!(parse_agent(&json!({ "id": "Bad Id", "name": "A" })), None);
        assert_eq!(parse_agent(&json!({ "id": "abc123", "name": " " })), None);
    }

    /// lists the presets, changed or not, then the user's own
    #[test]
    fn lists_the_presets_then_the_users_own() {
        let presets = preset_agents(&preset_words());
        let changed = Agent { prompt: "Mine.".into(), ..presets[1].clone() };
        let own = Agent { id: "abc123".into(), name: "Zed".into(), ..presets[0].clone() };
        let list = library_of(&presets, &[own, changed]);
        let seen: Vec<_> = list.iter().map(|each| (each.agent.id.as_str(), each.preset, each.modified)).collect();
        let mut expected: Vec<_> = PRESETS.iter().enumerate().map(|(index, each)| (each.id, true, index == 1)).collect();
        expected.push(("abc123", false, false));
        assert_eq!(seen, expected);
        assert_eq!(list[1].agent.prompt, "Mine.");
    }

    /// keeps a changed preset until reset, removes the user's own only,
    #[test]
    fn keeps_a_changed_preset_until_reset() {
        let folder = folder();
        let file = folder.path().join("agents.json");
        let mut agents = loaded(&file);
        let designer = agents.get("designer").unwrap().agent;
        agents.save(Agent { prompt: "Only pink.".into(), ..designer.clone() }).unwrap();
        assert!(agents.get("designer").unwrap().modified);
        agents.save(designer.clone()).unwrap();
        assert!(!agents.get("designer").unwrap().modified, "changed back: no change kept");
        agents.save(Agent { prompt: "Only blue.".into(), ..designer.clone() }).unwrap();
        agents.reset("designer").unwrap();
        assert_eq!(agents.get("designer").unwrap().agent.prompt, designer.prompt);
        agents.save(Agent { id: "abc123".into(), name: "Zed".into(), ..designer.clone() }).unwrap();
        agents.remove("designer").unwrap();
        let mut again = loaded(&file);
        assert!(again.get("abc123").is_some() && again.get("designer").is_some());
        again.remove("abc123").unwrap();
        assert!(again.get("abc123").is_none());
        assert!(loaded(&file).get("abc123").is_none());
    }

    /// turns the crew's agents of before into agents of the library, and the crew forgets them
    #[test]
    fn adopts_the_crews_agents() {
        let office = folder();
        let crew_file = office.path().join("crew.json");
        let members = json!({ "members": [
            { "name": "Julien", "look": null, "self": true },
            { "name": "Ana", "look": null, "jobs": ["design"], "agent": { "role": "Designer", "prompt": "Real apps first.", "model": "haiku", "skills": ["kit:design"] } },
            { "name": "Tom", "look": null },
        ] });
        std::fs::write(&crew_file, members.to_string()).unwrap();
        let mut crew = Crew::new(crew_file.clone());
        crew.load();
        let mut agents = loaded(&office.path().join("agents.json"));
        let ids = agents.adopt(crew.legacy_agents()).unwrap();
        crew.drop_legacy_agents().unwrap();
        let ana = agents.get(ids.get("Ana").unwrap()).unwrap();
        assert_eq!(
            (ana.agent.name.as_str(), ana.agent.role.as_str(), ana.agent.prompt.as_str(), ana.agent.model.as_str(), ana.preset),
            ("Ana", "Designer", "Real apps first.", "haiku", false)
        );
        assert_eq!(ana.agent.skills, ["kit:design"]);
        assert!(!std::fs::read_to_string(&crew_file).unwrap().contains("agent"));
        assert_eq!(crew.list().iter().map(|each| each.name.as_str()).collect::<Vec<_>>(), ["Julien"]);
        crew.load();
        assert!(crew.legacy_agents().is_empty());
    }

    // not carried: takes the agents messages from the page
    // because: it tests the reading of a page's messages (server/messages.ts), which is carried over with the other messages

    /// takes the role as the name
    #[test]
    fn takes_the_role_as_the_name() {
        assert_eq!(without_first_name(of("abc123", "Bibi", "Produit")).name, "Produit");
        assert_eq!(without_first_name(of("developer", "Pico", "Développeur")).name, "Développeur");
    }

    /// keeps a name the user chose for a preset, and an agent without a role
    #[test]
    fn keeps_a_chosen_name() {
        assert_eq!(without_first_name(of("developer", "Mon dev", "Développeur")).name, "Mon dev");
        assert_eq!(without_first_name(of("abc123", "Bibi", "")).name, "Bibi");
    }

    #[test]
    fn renames_the_agents_of_first_names_and_saves_them_once() {
        let folder = folder();
        let file = folder.path().join("agents.json");
        let saved = json!({ "agents": [
            { "id": "developer", "name": "Pico", "role": "Dev", "prompt": "Mine.", "model": "", "effort": "", "skills": [] },
            { "id": "developer", "name": "Twice" },
            { "id": "bad id", "name": "x" },
        ] });
        std::fs::write(&file, saved.to_string()).unwrap();
        let agents = loaded(&file);
        let renamed = |agents: &Agents, id: &str| agents.renamed.get(id).map(|each| (each.from.clone(), each.to.clone()));
        assert_eq!(renamed(&agents, "developer"), Some(("Pico".into(), "Dev".into())));
        let designer = preset_agents(&preset_words()).into_iter().find(|each| each.id == "designer").unwrap().name;
        assert_eq!(renamed(&agents, "designer"), Some(("Lulu".into(), designer)), "a preset never saved");
        let written: Value = serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
        assert_eq!((written["agents"].as_array().unwrap().len(), &written["agents"][0]["name"]), (1, &json!("Dev")));
    }

    #[test]
    fn sets_aside_a_file_that_is_no_object_and_takes_no_more_than_sixty_agents_of_the_users() {
        let folder = folder();
        let file = folder.path().join("agents.json");
        std::fs::write(&file, "[1]").unwrap();
        let mut agents = loaded(&file);
        let aside = std::fs::read_dir(folder.path()).unwrap().flatten().find(|entry| entry.file_name().to_string_lossy().starts_with("agents.json.corrupt-")).expect("set aside");
        assert_eq!(std::fs::read_to_string(aside.path()).unwrap(), "[1]");
        for n in 0..MAX_AGENTS {
            assert!(agents.save(of(&format!("own-{n}"), "n", "")).unwrap());
        }
        assert!(!agents.save(of("one-more", "n", "")).unwrap());
        assert_eq!(agents.create(of("", "n", "")).unwrap(), None);
        assert!(agents.save(of("own-1", "renamed", "")).unwrap(), "one already there is still saved");
        assert!(agents.save(of("designer", "Mine", "")).unwrap(), "a preset does not count");
        agents.remove("own-2").unwrap();
        let made = agents.create(of("", "New", "")).unwrap().unwrap();
        assert_eq!((made.agent.id.len(), made.agent.name.as_str()), (12, "New"));
    }
}
