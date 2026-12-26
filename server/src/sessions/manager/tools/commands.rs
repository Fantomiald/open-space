//! The slash commands and the models: those each process lists, and those probed for each folder.

use futures_util::FutureExt;
use shared::types::{OwnMessage, Record, SlashCommand};
use tokio::task::spawn_local;

use crate::base::text;
use crate::claude::process::Catalog;
use crate::sessions::manager::{Probe, SessionManager};

const MAX_COMMAND_DESCRIPTION: i64 = 200;

impl SessionManager {
    /// A process started: the folder's commands may have changed since they were probed (a skill added). Without a probe,
    /// the names it lists are the commands.
    pub(crate) fn on_init_commands(&self, id: &str, names: Vec<String>) {
        if self.deps.probe_catalog().is_some() {
            if let Some(info) = self.get(id).map(|session| session.snapshot()) {
                self.probe_folder(&info.cwd, info.untrusted == Some(true));
            }
        } else if !names.is_empty() {
            self.state.borrow_mut().command_names = names;
            self.refresh_commands();
        }
    }

    pub(crate) fn set_command_details(&self, commands: Vec<SlashCommand>) {
        if self.deps.probe_catalog().is_some() {
            return;
        }
        let mut details: Record<SlashCommand> = Record::default();
        for mut command in commands {
            command.description = command.description.map(|words| text::slice(&words, 0, Some(MAX_COMMAND_DESCRIPTION)));
            details.insert(command.name.clone(), command);
        }
        self.state.borrow_mut().command_details = details;
        self.refresh_commands();
    }

    /// The init message is the authority on which commands exist; commands_changed only adds descriptions.
    fn refresh_commands(&self) {
        let next: Vec<SlashCommand> = {
            let state = self.state.borrow();
            if state.command_names.is_empty() {
                state.command_details.iter().map(|(_, command)| command.clone()).collect()
            } else {
                let named = |name: &String| {
                    state.command_details.get(name).cloned().unwrap_or_else(|| SlashCommand { name: name.clone(), description: None, argument_hint: None, aliases: None })
                };
                state.command_names.iter().map(named).collect()
            }
        };
        if next == self.state.borrow().commands {
            return;
        }
        self.state.borrow_mut().commands.clone_from(&next);
        self.tell(OwnMessage::Commands { commands: next });
        self.save();
    }

    /// The commands of no folder in particular (from the home folder, with the user's settings only), then those of each
    /// session folder, one after the other: a probe is a short claude process.
    pub(crate) fn probe_all(&self) {
        if self.deps.probe_catalog().is_none() {
            return;
        }
        let manager = self.rc();
        spawn_local(async move {
            let home = manager.deps.home().to_string_lossy().into_owned();
            manager.probe(&home, true, true).await;
            let mut folders: Vec<(String, bool)> = Vec::new();
            for info in manager.list() {
                let untrusted = info.untrusted == Some(true);
                match folders.iter_mut().find(|(cwd, _)| *cwd == info.cwd) {
                    Some(folder) => folder.1 = untrusted,
                    None => folders.push((info.cwd, untrusted)),
                }
            }
            for (cwd, untrusted) in folders {
                manager.probe(&cwd, untrusted, false).await;
            }
        });
    }

    /// Probes a folder unless it is being probed already.
    pub(crate) fn probe_folder(&self, cwd: &str, untrusted: bool) {
        drop(self.probe(cwd, untrusted, false));
    }

    /// The probe of a folder, started if none is under way; `global`: its commands become the commands of no folder.
    fn probe(&self, cwd: &str, untrusted: bool, global: bool) -> Probe {
        let running = self.state.borrow().probes.get(cwd).cloned();
        if let Some(running) = running {
            return running;
        }
        let Some(probe) = self.deps.probe_catalog().filter(|_| !self.stopping()) else { return async {}.boxed_local().shared() };
        let (manager, folder) = (self.this.clone(), cwd.to_owned());
        let asked = probe(folder.clone(), untrusted);
        let done = async move {
            let found = asked.await;
            if let Some(manager) = manager.upgrade() {
                manager.probed(&folder, global, found);
            }
        }
        .boxed_local()
        .shared();
        self.state.borrow_mut().probes.insert(cwd.to_owned(), done.clone());
        spawn_local(done.clone());
        done
    }

    fn probed(&self, cwd: &str, global: bool, found: Result<Catalog, String>) {
        self.state.borrow_mut().probes.remove(cwd);
        if self.stopping() {
            return;
        }
        let Catalog { commands, models } = match found {
            Ok(catalog) => catalog,
            Err(error) => return self.deps.log(&format!("cannot probe the commands of {cwd}: {error}")),
        };
        if !models.is_empty() && models != self.state.borrow().models {
            self.state.borrow_mut().models.clone_from(&models);
            self.tell(OwnMessage::Models { models });
        }
        if global {
            self.state.borrow_mut().commands.clone_from(&commands);
            self.tell(OwnMessage::Commands { commands });
            self.save();
        } else if self.state.borrow().folder_commands.get(cwd) != Some(&commands) {
            self.state.borrow_mut().folder_commands.insert(cwd.to_owned(), commands.clone());
            self.tell(OwnMessage::FolderCommands { cwd: cwd.to_owned(), commands });
        }
    }
}
