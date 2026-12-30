//! The servers the sessions' own programs listen with: a dev server run in a terminal tab, or by the agent. Only what
//! descends from a shell or an agent Snowkite started counts, so nothing else can be shown or stopped.

use std::collections::{BTreeMap, HashMap, HashSet};

use super::processes::{Listening, Output, Process};

const HIGHEST_PORT: u16 = 32_767;
const AGENT_SETTLES: u64 = 60;
const SAME_START: u64 = 2;
const SHELLS: [&str; 10] = ["sh", "bash", "zsh", "fish", "dash", "ksh", "cmd", "powershell", "pwsh", "nu"];

#[derive(Debug, Clone, PartialEq)]
pub enum Launcher {
    Agent,
    Shell,
    Command(String),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Root {
    pub session_id: String,
    pub pid: u32,
    pub launcher: Launcher,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Server {
    pub session_id: String,
    pub port: u16,
    pub name: String,
    pub task: Option<String>,
}

#[derive(Debug, Clone)]
struct Owned {
    started: u64,
    session_id: String,
    launch: u32,
    named: Option<String>,
}

#[derive(Debug, Default)]
pub struct Watch {
    owned: HashMap<u32, Owned>,
    servers: Vec<(Server, u32)>,
}

fn is_shell(name: &str) -> bool {
    let name = name.rsplit(['/', '\\']).next().unwrap_or(name).trim_start_matches('-');
    let name = name.strip_suffix(".exe").unwrap_or(name);
    SHELLS.iter().any(|shell| shell.eq_ignore_ascii_case(name))
}

fn task_of(file: &str) -> Option<&str> {
    let (folder, name) = file.rsplit_once('/')?;
    name.strip_suffix(".output").filter(|_| folder.ends_with("/tasks"))
}

impl Watch {
    pub fn follow(&mut self, roots: &[Root], processes: &[Process]) -> Vec<u32> {
        let by_pid: HashMap<u32, &Process> = processes.iter().map(|process| (process.pid, process)).collect();
        let mut children: HashMap<u32, Vec<&Process>> = HashMap::new();
        for process in processes {
            children.entry(process.parent).or_default().push(process);
        }
        self.owned.retain(|pid, owned| by_pid.get(pid).is_some_and(|process| process.started.abs_diff(owned.started) <= SAME_START));
        for root in roots {
            let Some(own) = by_pid.get(&root.pid) else { continue };
            let named = if let Launcher::Command(name) = &root.launcher { Some(name.clone()) } else { None };
            let claims: Vec<(&Process, u32)> = match &root.launcher {
                Launcher::Command(_) => vec![(own, root.pid)],
                Launcher::Shell => children.get(&root.pid).into_iter().flatten().map(|child| (*child, child.pid)).collect(),
                Launcher::Agent => {
                    let asked = |child: &&&Process| is_shell(&child.name) || child.started > own.started + AGENT_SETTLES;
                    children.get(&root.pid).into_iter().flatten().filter(asked).map(|child| (*child, child.pid)).collect()
                }
            };
            let mut waiting = claims;
            let mut seen = HashSet::from([root.pid]);
            while let Some((process, launch)) = waiting.pop() {
                if process.pid != root.pid && !seen.insert(process.pid) {
                    continue;
                }
                self.owned.insert(process.pid, Owned { started: process.started, session_id: root.session_id.clone(), launch, named: named.clone() });
                waiting.extend(children.get(&process.pid).into_iter().flatten().filter(|child| child.pid != root.pid).map(|child| (*child, launch)));
            }
        }
        let mut pids: Vec<u32> = self.owned.keys().copied().collect();
        pids.sort_unstable();
        pids
    }

    pub fn listen(&mut self, listening: &[Listening], processes: &[Process]) -> Vec<Server> {
        let mut found: BTreeMap<(String, u16), (Server, u32)> = BTreeMap::new();
        for Listening { pid, port } in listening {
            let Some(owned) = self.owned.get(pid).filter(|_| *port <= HIGHEST_PORT) else { continue };
            let program = processes.iter().find(|process| process.pid == *pid).map(|process| process.name.rsplit(['/', '\\']).next().unwrap_or_default());
            let name = owned.named.clone().or_else(|| program.map(str::to_owned)).unwrap_or_default();
            let server = Server { session_id: owned.session_id.clone(), port: *port, name, task: None };
            found.entry((owned.session_id.clone(), *port)).or_insert((server, *pid));
        }
        self.servers = found.into_values().collect();
        self.servers()
    }

    pub fn servers(&self) -> Vec<Server> {
        self.servers.iter().map(|(server, _)| server.clone()).collect()
    }

    pub fn serving(&self) -> Vec<u32> {
        let launches: HashSet<u32> = self.servers.iter().filter_map(|(_, pid)| Some(self.owned.get(pid)?.launch)).collect();
        let mut pids: Vec<u32> = self.owned.iter().filter(|(_, owned)| launches.contains(&owned.launch)).map(|(pid, _)| *pid).collect();
        pids.sort_unstable();
        pids
    }

    pub fn write(&mut self, outputs: &[Output]) -> Vec<Server> {
        let tasks: HashMap<u32, &str> = outputs.iter().filter_map(|output| Some((self.owned.get(&output.pid)?.launch, task_of(&output.file)?))).collect();
        for (server, pid) in &mut self.servers {
            server.task = self.owned.get(pid).and_then(|owned| tasks.get(&owned.launch)).map(|task| (*task).to_owned());
        }
        self.servers()
    }

    pub fn launch_of(&self, session_id: &str, port: u16) -> Vec<u32> {
        let listener = self.servers.iter().find(|(server, _)| server.session_id == session_id && server.port == port).map(|(_, pid)| pid);
        let Some(launch) = listener.and_then(|pid| self.owned.get(pid)).map(|owned| owned.launch) else { return Vec::new() };
        let mut pids: Vec<u32> = self.owned.iter().filter(|(_, owned)| owned.launch == launch && owned.session_id == session_id).map(|(pid, _)| *pid).collect();
        pids.sort_unstable();
        pids
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn process(pid: u32, parent: u32, name: &str, started: u64) -> Process {
        Process { pid, parent, name: name.to_owned(), started }
    }

    fn root(session: &str, pid: u32, launcher: Launcher) -> Root {
        Root { session_id: session.to_owned(), pid, launcher }
    }

    fn server(session: &str, port: u16, name: &str) -> Server {
        Server { session_id: session.to_owned(), port, name: name.to_owned(), task: None }
    }

    fn look(watch: &mut Watch, roots: &[Root], processes: &[Process], listening: &[(u32, u16)]) -> Vec<Server> {
        watch.follow(roots, processes);
        let listening: Vec<Listening> = listening.iter().map(|&(pid, port)| Listening { pid, port }).collect();
        watch.listen(&listening, processes)
    }

    #[test]
    fn only_what_a_tab_or_an_agent_started_is_a_server() {
        let mut watch = Watch::default();
        let processes = [
            process(10, 1, "/bin/zsh", 100),
            process(11, 10, "npm", 110),
            process(12, 11, "node", 111),
            process(20, 1, "claude", 100),
            process(21, 20, "/bin/zsh", 200),
            process(22, 21, "python3", 200),
            process(90, 1, "postgres", 5),
        ];
        let roots = [root("a", 10, Launcher::Shell), root("b", 20, Launcher::Agent)];
        let found = look(&mut watch, &roots, &processes, &[(12, 5173), (22, 8000), (90, 5432), (12, 5173), (12, 52_000)]);
        assert_eq!(found, [server("a", 5173, "node"), server("b", 8000, "python3")]);
        assert_eq!(watch.launch_of("a", 5173), [11, 12], "the tab's shell stays");
        assert_eq!(watch.launch_of("b", 5173), Vec::<u32>::new(), "the server of another session");
        assert_eq!(watch.launch_of("a", 5432), Vec::<u32>::new(), "a server nobody here started");
    }

    #[test]
    fn a_command_run_by_its_name_is_the_whole_tab() {
        let mut watch = Watch::default();
        let processes = [process(10, 1, "npm", 100), process(11, 10, "sh", 100), process(12, 11, "node", 101)];
        assert_eq!(look(&mut watch, &[root("a", 10, Launcher::Command("dev".to_owned()))], &processes, &[(12, 3000)]), [server("a", 3000, "dev")]);
        assert_eq!(watch.launch_of("a", 3000), [10, 11, 12]);
    }

    #[test]
    fn the_tools_an_agent_starts_with_are_not_servers_and_what_it_runs_without_a_shell_is() {
        let mut watch = Watch::default();
        let processes = [process(20, 1, "codex", 100), process(21, 20, "node", 103), process(22, 20, "node", 400), process(23, 21, "sh", 104), process(24, 23, "node", 104)];
        assert_eq!(look(&mut watch, &[root("b", 20, Launcher::Agent)], &processes, &[(21, 4001), (24, 4002), (22, 3000)]), [server("b", 3000, "node")]);
    }

    #[test]
    fn a_server_is_tied_to_the_task_its_launch_writes_for() {
        let mut watch = Watch::default();
        let processes = [
            process(20, 1, "claude", 100),
            process(21, 20, "zsh", 200),
            process(22, 21, "node", 201),
            process(23, 20, "zsh", 200),
            process(24, 23, "node", 201),
            process(25, 20, "zsh", 200),
        ];
        look(&mut watch, &[root("b", 20, Launcher::Agent)], &processes, &[(22, 3000), (22, 3001), (24, 4000)]);
        assert_eq!(watch.serving(), [21, 22, 23, 24], "a command that serves nothing is not looked at");
        let output = |pid, file: &str| Output { pid, file: file.to_owned() };
        let found = watch.write(&[output(21, "/tmp/tasks/b1.output"), output(22, "/dev/null"), output(23, "/tmp/logs/b2.output")]);
        let tasks: Vec<_> = found.iter().map(|server| (server.port, server.task.as_deref())).collect();
        assert_eq!(tasks, [(3000, Some("b1")), (3001, Some("b1")), (4000, None)]);
    }

    #[test]
    fn a_server_left_by_the_shell_that_started_it_is_still_known() {
        let mut watch = Watch::default();
        let roots = [root("b", 20, Launcher::Agent)];
        let agent = process(20, 1, "claude", 100);
        look(&mut watch, &roots, &[agent.clone(), process(21, 20, "zsh", 200), process(22, 21, "node", 201)], &[(22, 3000)]);
        let orphan = [agent.clone(), process(22, 1, "node", 202)];
        assert_eq!(look(&mut watch, &roots, &orphan, &[(22, 3000)]), [server("b", 3000, "node")]);
        assert_eq!(watch.launch_of("b", 3000), [22]);
        let another = [agent, process(22, 1, "nginx", 900)];
        assert_eq!(look(&mut watch, &roots, &another, &[(22, 3000)]), [], "its number went to a program of someone else");
        assert_eq!(watch.launch_of("b", 3000), Vec::<u32>::new());
    }
}
