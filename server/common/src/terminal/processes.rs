//! The programs of this computer and the ports they listen on, as the system tells them: never their arguments nor their
//! environment, which may hold a key.

#[derive(Debug, Clone, PartialEq)]
pub struct Process {
    pub pid: u32,
    pub parent: u32,
    pub name: String,
    /// in seconds, from any fixed point
    pub started: u64,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Listening {
    pub pid: u32,
    pub port: u16,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Output {
    pub pid: u32,
    pub file: String,
}

pub use system::{end, listening, outputs, processes};

#[cfg(not(target_os = "linux"))]
async fn said(program: &str, args: &[&str]) -> String {
    let mut command = tokio::process::Command::new(program);
    command.args(args).env("LC_ALL", "C").stdin(std::process::Stdio::null()).stderr(std::process::Stdio::null()).kill_on_drop(true);
    #[cfg(windows)]
    command.creation_flags(windows_sys::Win32::System::Threading::CREATE_NO_WINDOW);
    let ran = tokio::time::timeout(std::time::Duration::from_secs(5), command.output()).await;
    ran.ok().and_then(Result::ok).map(|output| String::from_utf8_lossy(&output.stdout).into_owned()).unwrap_or_default()
}

#[cfg(any(target_os = "macos", test))]
fn elapsed(written: &str) -> Option<u64> {
    let (days, time) = written.split_once('-').map_or((0, written), |(days, time)| (days.parse().unwrap_or_default(), time));
    let seconds = time.split(':').try_fold(0, |total, part| Some(total * 60 + part.parse::<u64>().ok()?))?;
    Some(days * 86_400 + seconds)
}

#[cfg(any(target_os = "macos", test))]
fn processes_in(listed: &str, now: u64) -> Vec<Process> {
    let read = |line: &str| {
        let mut words = line.split_whitespace();
        let (pid, parent) = (words.next()?.parse().ok()?, words.next()?.parse().ok()?);
        let started = now.saturating_sub(elapsed(words.next()?)?);
        Some(Process { pid, parent, started, name: words.collect::<Vec<_>>().join(" ") })
    };
    listed.lines().filter_map(read).collect()
}

#[cfg(any(target_os = "macos", test))]
fn listening_in(listed: &str) -> Vec<Listening> {
    let mut pid = 0;
    let mut found = Vec::new();
    for line in listed.lines() {
        if let Some(number) = line.strip_prefix('p') {
            pid = number.parse().unwrap_or_default();
        } else if let Some(port) = line.strip_prefix('n').and_then(|address| address.rsplit(':').next()?.parse().ok())
            && pid != 0
        {
            found.push(Listening { pid, port });
        }
    }
    found
}

#[cfg(any(target_os = "macos", test))]
fn outputs_in(listed: &str) -> Vec<Output> {
    let mut pid = 0;
    let mut found = Vec::new();
    for line in listed.lines() {
        if let Some(number) = line.strip_prefix('p') {
            pid = number.parse().unwrap_or_default();
        } else if let Some(file) = line.strip_prefix('n').filter(|file| pid != 0 && file.starts_with('/')) {
            found.push(Output { pid, file: file.to_owned() });
        }
    }
    found
}

#[cfg(any(windows, test))]
fn listening_in_netstat(listed: &str) -> Vec<Listening> {
    let read = |line: &str| {
        let words: Vec<&str> = line.split_whitespace().collect();
        let [protocol, local, remote, .., pid] = words[..] else { return None };
        // the state's name is in the language of the system, a listening one has no other end
        let listens = protocol.eq_ignore_ascii_case("tcp") && words.len() == 5 && matches!(remote, "0.0.0.0:0" | "[::]:0");
        listens.then_some(Listening { pid: pid.parse().ok()?, port: local.rsplit(':').next()?.parse().ok()? })
    };
    listed.lines().filter_map(read).collect()
}

#[cfg(any(target_os = "linux", test))]
fn stat_of(written: &str) -> Option<(String, u32, u64)> {
    let (start, rest) = written.rsplit_once(')')?;
    let name = start.split_once('(')?.1;
    let words: Vec<&str> = rest.split_whitespace().collect();
    Some((name.to_owned(), words.get(1)?.parse().ok()?, words.get(19)?.parse().ok()?))
}

#[cfg(any(target_os = "linux", test))]
fn sockets_in(table: &str) -> Vec<(u64, u16)> {
    let read = |line: &str| {
        let words: Vec<&str> = line.split_whitespace().collect();
        let listens = words.get(3) == Some(&"0A");
        let port = u16::from_str_radix(words.get(1)?.rsplit(':').next()?, 16).ok()?;
        listens.then_some((words.get(9)?.parse().ok()?, port))
    };
    table.lines().filter_map(read).collect()
}

#[cfg(unix)]
fn signal(pids: &[u32], signal: i32) {
    for pid in pids.iter().filter_map(|pid| libc::pid_t::try_from(*pid).ok()).filter(|pid| *pid > 1) {
        // SAFETY: kill takes two numbers and touches no memory
        unsafe { libc::kill(pid, signal) };
    }
}

#[cfg(target_os = "macos")]
mod system {
    use std::time::{SystemTime, UNIX_EPOCH};

    use super::{Listening, Output, Process, listening_in, outputs_in, processes_in, said, signal};

    pub async fn processes() -> Vec<Process> {
        let now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |since| since.as_secs());
        processes_in(&said("/bin/ps", &["-axo", "pid=,ppid=,etime=,comm="]).await, now)
    }

    pub async fn listening(pids: &[u32]) -> Vec<Listening> {
        let pids = pids.iter().map(u32::to_string).collect::<Vec<_>>().join(",");
        listening_in(&said("/usr/sbin/lsof", &["-nP", "-w", "-a", "-p", &pids, "-iTCP", "-sTCP:LISTEN", "-Fpn"]).await)
    }

    pub async fn outputs(pids: &[u32]) -> Vec<Output> {
        let pids = pids.iter().map(u32::to_string).collect::<Vec<_>>().join(",");
        outputs_in(&said("/usr/sbin/lsof", &["-nP", "-w", "-a", "-p", &pids, "-d", "1", "-Fpn"]).await)
    }

    pub fn end(pids: &[u32], at_once: bool) {
        signal(pids, if at_once { libc::SIGKILL } else { libc::SIGTERM });
    }
}

#[cfg(target_os = "linux")]
mod system {
    use std::collections::HashMap;
    use std::fs;

    use super::{Listening, Output, Process, signal, sockets_in, stat_of};

    pub async fn processes() -> Vec<Process> {
        let read = |entry: fs::DirEntry| {
            let pid = entry.file_name().to_str()?.parse().ok()?;
            let (name, parent, ticks) = stat_of(&fs::read_to_string(entry.path().join("stat")).ok()?)?;
            Some(Process { pid, parent, name, started: ticks / 100 })
        };
        fs::read_dir("/proc").into_iter().flatten().flatten().filter_map(read).collect()
    }

    pub async fn listening(pids: &[u32]) -> Vec<Listening> {
        let mut found = Vec::new();
        for &pid in pids {
            let held: Vec<u64> = fs::read_dir(format!("/proc/{pid}/fd"))
                .into_iter()
                .flatten()
                .flatten()
                .filter_map(|file| fs::read_link(file.path()).ok()?.to_str()?.strip_prefix("socket:[")?.strip_suffix(']')?.parse().ok())
                .collect();
            if held.is_empty() {
                continue;
            }
            let tables = ["tcp", "tcp6"].map(|table| fs::read_to_string(format!("/proc/{pid}/net/{table}")).unwrap_or_default());
            let sockets: HashMap<u64, u16> = tables.iter().flat_map(|table| sockets_in(table)).collect();
            found.extend(held.iter().filter_map(|socket| sockets.get(socket)).map(|&port| Listening { pid, port }));
        }
        found
    }

    pub async fn outputs(pids: &[u32]) -> Vec<Output> {
        let read = |&pid: &u32| Some(Output { pid, file: fs::read_link(format!("/proc/{pid}/fd/1")).ok()?.to_str()?.to_owned() });
        pids.iter().filter_map(read).filter(|output| output.file.starts_with('/')).collect()
    }

    pub fn end(pids: &[u32], at_once: bool) {
        signal(pids, if at_once { libc::SIGKILL } else { libc::SIGTERM });
    }
}

#[cfg(windows)]
mod system {
    use std::mem::{size_of, zeroed};

    use windows_sys::Win32::Foundation::{CloseHandle, FILETIME, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::System::Diagnostics::ToolHelp::{CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS};
    use windows_sys::Win32::System::Threading::{GetProcessTimes, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION};

    use super::{Listening, Output, Process, listening_in_netstat, said};
    use crate::terminal::pty::end_tree;

    fn started(pid: u32) -> Option<u64> {
        // SAFETY: the handle is ours and closed here, the times are written into four of our own
        unsafe {
            let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
            if process.is_null() {
                return None;
            }
            let mut times: [FILETIME; 4] = zeroed();
            let [created, exited, kernel, user] = &mut times;
            let told = GetProcessTimes(process, created, exited, kernel, user);
            CloseHandle(process);
            (told != 0).then(|| ((u64::from(times[0].dwHighDateTime) << 32) | u64::from(times[0].dwLowDateTime)) / 10_000_000)
        }
    }

    pub async fn processes() -> Vec<Process> {
        let mut found = Vec::new();
        // SAFETY: the snapshot is ours and closed here, each entry is written into one of our own that says its size
        unsafe {
            let snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
            if snapshot == INVALID_HANDLE_VALUE {
                return found;
            }
            let mut entry: PROCESSENTRY32W = zeroed();
            entry.dwSize = size_of::<PROCESSENTRY32W>() as u32;
            let mut more = Process32FirstW(snapshot, &mut entry);
            while more != 0 {
                let end = entry.szExeFile.iter().position(|unit| *unit == 0).unwrap_or(entry.szExeFile.len());
                if let Some(started) = started(entry.th32ProcessID) {
                    found.push(Process { pid: entry.th32ProcessID, parent: entry.th32ParentProcessID, name: String::from_utf16_lossy(&entry.szExeFile[..end]), started });
                }
                more = Process32NextW(snapshot, &mut entry);
            }
            CloseHandle(snapshot);
        }
        // a parent's number may have gone to a program started since
        let born: std::collections::HashMap<u32, u64> = found.iter().map(|process| (process.pid, process.started)).collect();
        for process in &mut found {
            if born.get(&process.parent).is_some_and(|parent| *parent > process.started) {
                process.parent = 0;
            }
        }
        found
    }

    pub async fn listening(pids: &[u32]) -> Vec<Listening> {
        let mut found = listening_in_netstat(&said("netstat.exe", &["-ano", "-p", "TCP"]).await);
        found.extend(listening_in_netstat(&said("netstat.exe", &["-ano", "-p", "TCPv6"]).await));
        found.retain(|each| pids.contains(&each.pid));
        found
    }

    pub async fn outputs(_pids: &[u32]) -> Vec<Output> {
        Vec::new()
    }

    pub fn end(pids: &[u32], _at_once: bool) {
        pids.iter().for_each(|pid| end_tree(*pid));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_programs_ps_lists_are_read() {
        let listed = "    1     0 12-03:04:05 /sbin/launchd\n  501     1    02:03 /Applications/My App.app/Contents/MacOS/My App\n junk\n";
        let found = processes_in(listed, 2_000_000);
        assert_eq!(found[0], Process { pid: 1, parent: 0, name: "/sbin/launchd".to_owned(), started: 2_000_000 - 12 * 86_400 - 3 * 3600 - 245 });
        assert_eq!((found[1].pid, found[1].name.as_str(), found[1].started), (501, "/Applications/My App.app/Contents/MacOS/My App", 2_000_000 - 123));
        assert_eq!(found.len(), 2);
    }

    #[test]
    fn the_ports_lsof_lists_are_read() {
        let listed = "p12\nf22\nn*:5173\nf23\nn[::1]:5174\np40\nf5\nn127.0.0.1:8000\nnodd\n";
        assert_eq!(listening_in(listed), [Listening { pid: 12, port: 5173 }, Listening { pid: 12, port: 5174 }, Listening { pid: 40, port: 8000 }]);
    }

    #[test]
    fn the_files_lsof_lists_are_read() {
        let listed = "p12\nf1\nn/tmp/a b/tasks/b1.output\np40\nf1\nn->0x43815422c6245d6c\n";
        assert_eq!(outputs_in(listed), [Output { pid: 12, file: "/tmp/a b/tasks/b1.output".to_owned() }]);
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn the_file_a_program_writes_to_is_seen() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().canonicalize().unwrap().join("b1.output");
        let mut child = std::process::Command::new("sleep").arg("30").stdout(std::fs::File::create(&file).unwrap()).spawn().unwrap();
        let found = outputs(&[child.id()]).await;
        child.kill().unwrap();
        child.wait().unwrap();
        assert_eq!(found, [Output { pid: child.id(), file: file.to_string_lossy().into_owned() }]);
    }

    #[test]
    fn the_ports_netstat_lists_are_read_in_any_language() {
        let listed = "  Proto  Lokale Adresse  Remoteadresse  Status  PID\r\n  TCP    0.0.0.0:3000   0.0.0.0:0   ABHÖREN   4242\r\n  TCP    [::1]:5173   [::]:0   ABHÖREN   77\r\n  TCP    127.0.0.1:3000   127.0.0.1:50000   HERGESTELLT   4242\r\n";
        assert_eq!(listening_in_netstat(listed), [Listening { pid: 4242, port: 3000 }, Listening { pid: 77, port: 5173 }]);
    }

    #[test]
    fn what_linux_says_of_a_program_and_its_sockets_is_read() {
        let stat = "4242 (my (odd) app) S 77 4242 4242 0 -1 4194560 1 0 0 0 0 0 0 0 20 0 1 0 987654 1 1";
        assert_eq!(stat_of(stat), Some(("my (odd) app".to_owned(), 77, 987_654)));
        let table = "  sl  local_address rem_address   st tx_queue rx_queue tr tm->when retrnsmt   uid  timeout inode\n   0: 0100007F:1435 00000000:0000 0A 00000000:00000000 00:00000000 00000000  1000        0 5555 1\n   1: 0100007F:1435 0100007F:9999 01 00000000:00000000 00:00000000 00000000  1000        0 5556 1\n";
        assert_eq!(sockets_in(table), [(5555, 5173)]);
    }

    #[tokio::test]
    async fn this_program_is_seen_listening_and_then_no_more() {
        let me = std::process::id();
        let socket = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = socket.local_addr().unwrap().port();
        assert!(processes().await.iter().any(|process| process.pid == me && process.parent > 0));
        assert!(listening(&[me]).await.contains(&Listening { pid: me, port }));
        drop(socket);
        assert!(!listening(&[me]).await.contains(&Listening { pid: me, port }));
    }
}
