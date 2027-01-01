use std::io;
use std::net::{Ipv4Addr, SocketAddr, SocketAddrV4, TcpListener, TcpStream};

const LOOKS: usize = 3;

pub fn of_this_user(client: SocketAddr, server: SocketAddr) -> bool {
    holder(client, server).unwrap_or(false)
}

/// None when no program of this system holds `client`. What the system does not say counts as another user's.
pub fn holder(client: SocketAddr, server: SocketAddr) -> Option<bool> {
    let (SocketAddr::V4(client), SocketAddr::V4(server)) = (client, server) else { return Some(false) };
    let mut unheard = None;
    for _ in 0..LOOKS {
        match system::owned(client, server) {
            Ok(None) => {}
            Ok(said) => return said,
            Err(_) => unheard = Some(false),
        }
    }
    unheard
}

pub fn in_wsl() -> bool {
    cfg!(target_os = "linux") && system::shared_with_another_system()
}

pub fn can_tell() -> bool {
    !system::shared_with_another_system() && knows_itself().unwrap_or(false)
}

fn knows_itself() -> io::Result<bool> {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
    let server = listener.local_addr()?;
    let stream = TcpStream::connect(server)?;
    let _accepted = listener.accept()?;
    Ok(of_this_user(stream.local_addr()?, server))
}

#[cfg(target_os = "macos")]
mod system {
    use std::ffi::{c_int, c_void};

    use super::*;

    const SOCKET: u32 = 0x1;
    const ENDS: u32 = 0x10;

    pub fn shared_with_another_system() -> bool {
        false
    }

    fn table() -> io::Result<Vec<u8>> {
        let name = c"net.inet.tcp.pcblist_n";
        let mut size = 0;
        // SAFETY: asks only for the size, written to `size`
        if unsafe { libc::sysctlbyname(name.as_ptr(), std::ptr::null_mut(), &mut size, std::ptr::null_mut(), 0) } != 0 {
            return Err(io::Error::last_os_error());
        }
        size += size / 4 + (64 << 10);
        let mut table = vec![0; size];
        // SAFETY: `table` holds `size` bytes, and `size` is then what was written
        if unsafe { libc::sysctlbyname(name.as_ptr(), table.as_mut_ptr().cast(), &mut size, std::ptr::null_mut(), 0) } != 0 {
            return Err(io::Error::last_os_error());
        }
        table.truncate(size);
        Ok(table)
    }

    fn number(record: &[u8], at: usize) -> Option<u32> {
        Some(u32::from_ne_bytes(record.get(at..at + 4)?.try_into().ok()?))
    }

    fn joins(ends: &[u8], client: SocketAddrV4, server: SocketAddrV4) -> bool {
        ends.get(16..18) == Some(&server.port().to_be_bytes()[..])
            && ends.get(18..20) == Some(&client.port().to_be_bytes()[..])
            && ends.get(60..64) == Some(&server.ip().octets()[..])
            && ends.get(76..80) == Some(&client.ip().octets()[..])
    }

    pub fn owned(client: SocketAddrV4, server: SocketAddrV4) -> io::Result<Option<bool>> {
        // since macOS 27.2 the table only holds the sockets of the program that asks: the others are then looked for in
        // the programs of this account. One of root is not listed there, and is refused.
        Ok(match in_table(client, server)? {
            None => held(client, server).then_some(true),
            said => said,
        })
    }

    fn in_table(client: SocketAddrV4, server: SocketAddrV4) -> io::Result<Option<bool>> {
        let table = table()?;
        // SAFETY: takes nothing and cannot fail
        let own = unsafe { libc::geteuid() };
        let mut at = number(&table, 0).unwrap_or(0).next_multiple_of(8) as usize;
        let mut found = false;
        while let (Some(length), Some(kind)) = (number(&table, at), number(&table, at + 4)) {
            let Some(record) = table.get(at..at + length as usize).filter(|record| record.len() > 24) else { break };
            match kind {
                ENDS => found = joins(record, client, server),
                SOCKET if found => return Ok(number(record, 64).map(|user| user == own || user == 0)),
                _ => {}
            }
            at += length.next_multiple_of(8) as usize;
        }
        Ok(None)
    }

    // <sys/proc_info.h>, what the libc crate does not declare
    const PROC_UID_ONLY: u32 = 4;
    const PROC_PIDFDSOCKETINFO: c_int = 3;
    const SOCKINFO_TCP: u32 = 2;
    const INI_IPV4: u8 = 0x1;
    /// the size of a `socket_fdinfo`
    const SOCKET_INFO: usize = 792;

    /// Whether a `socket_fdinfo` is the client's end of this very connection: both addresses and both ports.
    fn is_client_end(socket: &[u8; SOCKET_INFO], client: SocketAddrV4, server: SocketAddrV4) -> bool {
        number(socket, 256) == Some(SOCKINFO_TCP)
            && socket[288] & INI_IPV4 != 0
            && socket[264..266] == server.port().to_be_bytes()
            && socket[268..270] == client.port().to_be_bytes()
            && socket[308..312] == server.ip().octets()
            && socket[324..328] == client.ip().octets()
    }

    /// What one of libproc's lists holds: asked for its size, then for itself.
    fn all<T: Clone>(empty: T, list: impl Fn(*mut c_void, c_int) -> c_int) -> Vec<T> {
        let size = usize::try_from(list(std::ptr::null_mut(), 0)).unwrap_or(0);
        // with room for what starts in between
        let mut all = vec![empty; size / size_of::<T>() + 32];
        let written = list(all.as_mut_ptr().cast(), (all.len() * size_of::<T>()) as c_int);
        all.truncate(usize::try_from(written).unwrap_or(0) / size_of::<T>());
        all
    }

    /// Whether a program of this account holds the client's end.
    pub(super) fn held(client: SocketAddrV4, server: SocketAddrV4) -> bool {
        // SAFETY: takes nothing and cannot fail
        let own = unsafe { libc::geteuid() };
        // SAFETY: `into` is null with a size of 0, or holds `size` bytes
        let programs = all(0, |into, size| unsafe { libc::proc_listpids(PROC_UID_ONLY, own, into, size) });
        let mut socket = [0; SOCKET_INFO];
        programs.into_iter().any(|program| {
            let none = libc::proc_fdinfo { proc_fd: 0, proc_fdtype: 0 };
            // SAFETY: as above
            let files = all(none, |into, size| unsafe { libc::proc_pidinfo(program, libc::PROC_PIDLISTFDS, 0, into, size) });
            files.iter().filter(|file| file.proc_fdtype == libc::PROX_FDTYPE_SOCKET as u32).any(|file| {
                // SAFETY: `socket` holds the size given
                let written = unsafe { libc::proc_pidfdinfo(program, file.proc_fd, PROC_PIDFDSOCKETINFO, socket.as_mut_ptr().cast(), SOCKET_INFO as c_int) };
                written == SOCKET_INFO as c_int && is_client_end(&socket, client, server)
            })
        })
    }
}

#[cfg(target_os = "linux")]
mod system {
    use super::*;

    pub fn shared_with_another_system() -> bool {
        std::fs::read_to_string("/proc/sys/kernel/osrelease").is_ok_and(|release| release.to_ascii_lowercase().contains("microsoft"))
    }

    fn written(end: SocketAddrV4) -> String {
        format!("{:08X}:{:04X}", u32::from_ne_bytes(end.ip().octets()), end.port())
    }

    pub fn owned(client: SocketAddrV4, server: SocketAddrV4) -> io::Result<Option<bool>> {
        let (client, server) = (written(client), written(server));
        // SAFETY: takes nothing and cannot fail
        let own = unsafe { libc::geteuid() };
        let table = std::fs::read_to_string("/proc/net/tcp")?;
        Ok(table.lines().find_map(|line| {
            let fields: Vec<&str> = line.split_ascii_whitespace().collect();
            let [_, local, remote, _, _, _, _, user, _, inode, ..] = fields[..] else { return None };
            let user: u32 = (local == client && remote == server).then(|| user.parse().ok())??;
            Some(inode != "0" && (user == own || user == 0))
        }))
    }
}

#[cfg(windows)]
mod system {
    use windows_sys::Win32::Foundation::{CloseHandle, ERROR_INSUFFICIENT_BUFFER, HANDLE, NO_ERROR};
    use windows_sys::Win32::NetworkManagement::IpHelper::{GetExtendedTcpTable, MIB_TCPROW_OWNER_PID, TCP_TABLE_OWNER_PID_CONNECTIONS};
    use windows_sys::Win32::Networking::WinSock::AF_INET;
    use windows_sys::Win32::Security::{EqualSid, GetTokenInformation, TOKEN_QUERY, TOKEN_USER, TokenUser};
    use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcess, OpenProcessToken, PROCESS_QUERY_LIMITED_INFORMATION};

    use super::*;

    pub fn shared_with_another_system() -> bool {
        false
    }

    struct Handle(HANDLE);

    impl Drop for Handle {
        fn drop(&mut self) {
            // SAFETY: a handle this module opened, closed once
            unsafe { CloseHandle(self.0) };
        }
    }

    fn table() -> io::Result<Vec<u32>> {
        let mut size = 0;
        let mut table: Vec<u32> = Vec::new();
        loop {
            let into = if table.is_empty() { std::ptr::null_mut() } else { table.as_mut_ptr().cast() };
            // SAFETY: `into` is null with a size of 0, or holds `size` bytes
            match unsafe { GetExtendedTcpTable(into, &mut size, 0, AF_INET.into(), TCP_TABLE_OWNER_PID_CONNECTIONS, 0) } {
                NO_ERROR if !table.is_empty() => return Ok(table),
                NO_ERROR | ERROR_INSUFFICIENT_BUFFER => {
                    size += 4 << 10;
                    table = vec![0; (size as usize).div_ceil(4)];
                }
                error => return Err(io::Error::from_raw_os_error(error as i32)),
            }
        }
    }

    fn process(client: SocketAddrV4, server: SocketAddrV4) -> io::Result<Option<u32>> {
        let table = table()?;
        let address = |end: SocketAddrV4| u32::from_ne_bytes(end.ip().octets());
        let port = |written: u32| u16::from_be(written as u16);
        let rows = table[1..].as_chunks::<{ size_of::<MIB_TCPROW_OWNER_PID>() / 4 }>().0.iter().take(table[0] as usize);
        Ok(rows
            .map(|row| (row[1], port(row[2]), row[3], port(row[4]), row[5]))
            .find(|row| (row.0, row.1, row.2, row.3) == (address(client), client.port(), address(server), server.port()))
            .map(|row| row.4))
    }

    fn user(process: HANDLE) -> io::Result<Vec<u64>> {
        let mut token = std::ptr::null_mut();
        // SAFETY: `process` is open, and `token` is written to
        if unsafe { OpenProcessToken(process, TOKEN_QUERY, &mut token) } == 0 {
            return Err(io::Error::last_os_error());
        }
        let token = Handle(token);
        let mut user = vec![0_u64; 32];
        let mut size = 0;
        // SAFETY: `user` is aligned for a TOKEN_USER and holds the size given, larger than the largest one
        if unsafe { GetTokenInformation(token.0, TokenUser, user.as_mut_ptr().cast(), (user.len() * 8) as u32, &mut size) } == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(user)
    }

    pub fn owned(client: SocketAddrV4, server: SocketAddrV4) -> io::Result<Option<bool>> {
        let Some(id) = process(client, server)? else { return Ok(None) };
        if id == std::process::id() {
            return Ok(Some(true));
        }
        // SAFETY: takes no pointer
        let opened = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, id) };
        if opened.is_null() {
            return Ok(Some(false));
        }
        let opened = Handle(opened);
        let Ok(theirs) = user(opened.0) else { return Ok(Some(false)) };
        // SAFETY: takes nothing; the handle it gives needs no closing
        let ours = user(unsafe { GetCurrentProcess() })?;
        // SAFETY: both hold a TOKEN_USER whose SID lies in the same buffer, alive until the end
        Ok(Some(unsafe { EqualSid((*theirs.as_ptr().cast::<TOKEN_USER>()).User.Sid, (*ours.as_ptr().cast::<TOKEN_USER>()).User.Sid) } != 0))
    }
}

#[cfg(not(any(target_os = "macos", target_os = "linux", windows)))]
mod system {
    use super::*;

    pub fn shared_with_another_system() -> bool {
        true
    }

    pub fn owned(_: SocketAddrV4, _: SocketAddrV4) -> io::Result<Option<bool>> {
        Ok(None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn this_program_is_of_this_user() {
        assert!(knows_itself().unwrap());
    }

    #[test]
    fn a_connection_that_is_not_there_is_nobodys() {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let server = listener.local_addr().unwrap();
        let stream = TcpStream::connect(server).unwrap();
        let client = stream.local_addr().unwrap();
        assert!(of_this_user(client, server));
        assert!(!of_this_user(server, SocketAddr::from((Ipv4Addr::LOCALHOST, 1))));
        assert_eq!(holder(server, SocketAddr::from((Ipv4Addr::LOCALHOST, 1))), None);
        assert!(!of_this_user("[::1]:5001".parse().unwrap(), server));
    }

    /// libproc's own answer, whatever the table of this macOS shows.
    #[cfg(target_os = "macos")]
    fn held(client: SocketAddr, server: SocketAddr) -> bool {
        matches!((client, server), (SocketAddr::V4(client), SocketAddr::V4(server)) if system::held(client, server))
    }

    #[cfg(unix)]
    #[test]
    fn another_program_of_this_user_is_known_by_its_exact_ends() {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let server = listener.local_addr().unwrap();
        // `exec`: the program killed below is the one that holds the connection
        let script = format!("exec 3<>/dev/tcp/127.0.0.1/{}; exec sleep 30", server.port());
        let mut child = std::process::Command::new("bash").args(["-c", &script]).spawn().unwrap();
        let (_accepted, client) = listener.accept().unwrap();
        let elsewhere = |end: SocketAddr| SocketAddr::from(([127, 0, 0, 2], end.port()));
        let next = |end: SocketAddr| SocketAddr::from((Ipv4Addr::LOCALHOST, end.port() ^ 1));
        let found = of_this_user(client, server);
        let near = [(elsewhere(client), server), (client, elsewhere(server)), (next(client), server), (client, next(server))];
        let near = near.map(|(client, server)| of_this_user(client, server));
        #[cfg(target_os = "macos")]
        let listed = held(client, server);
        child.kill().unwrap();
        child.wait().unwrap();
        assert!(found);
        assert_eq!(near, [false; 4]);
        #[cfg(target_os = "macos")]
        assert_eq!((listed, held(client, server)), (true, false), "while it runs, and once nobody holds it");
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn another_account_is_told_apart_even_once_its_program_left() {
        use std::os::unix::process::CommandExt;
        // SAFETY: takes nothing and cannot fail
        if unsafe { libc::geteuid() } != 0 {
            return;
        }
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let server = listener.local_addr().unwrap();
        for (user, stays, ours) in [(65534, true, false), (65534, false, false), (0, true, true)] {
            let script = format!("exec 3<>/dev/tcp/127.0.0.1/{}; {}", server.port(), if stays { "sleep 5" } else { "true" });
            let mut child = std::process::Command::new("bash").args(["-c", &script]).uid(user).spawn().unwrap();
            let (_accepted, client) = listener.accept().unwrap();
            if !stays {
                child.wait().unwrap();
            }
            assert_eq!(of_this_user(client, server), ours, "{user} {stays}");
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}
