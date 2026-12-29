//! Processes and their listening ports, read from `/proc`. macOS answers
//! the same questions through libproc (in `lib.rs` and `system.rs`) and
//! `lsof`.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// The kernel cuts `comm` to this many bytes.
const COMM_MAX: usize = 15;

fn read(pid: i32, file: &str) -> Option<Vec<u8>> {
    std::fs::read(format!("/proc/{pid}/{file}")).ok()
}

/// The numeric entries of a `/proc` folder: processes or threads.
fn ids(dir: &str) -> impl Iterator<Item = i32> {
    std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| e.file_name().to_str()?.parse().ok())
}

/// Short name of a process, e.g. `zsh`. Readable for other users'
/// processes too (sudo runs as root).
pub fn process_name(pid: i32) -> Option<String> {
    let comm = String::from_utf8_lossy(&read(pid, "comm")?)
        .trim_end_matches('\n')
        .to_owned();
    if comm.len() < COMM_MAX {
        return (!comm.is_empty()).then_some(comm);
    }
    // Cut short, maybe: argv[0] has the whole name, unless the program
    // renamed itself to something else.
    let whole = process_args(pid)
        .and_then(|args| Some(args.first()?.rsplit('/').next()?.to_owned()))
        .filter(|name| name.starts_with(&comm));
    Some(whole.unwrap_or(comm))
}

pub fn process_cwd(pid: i32) -> Option<PathBuf> {
    std::fs::read_link(format!("/proc/{pid}/cwd")).ok()
}

/// A process's arguments, `argv[0]` first.
pub fn process_args(pid: i32) -> Option<Vec<String>> {
    parse_cmdline(&read(pid, "cmdline")?)
}

/// NUL-terminated arguments. Empty for kernel threads and zombies.
fn parse_cmdline(buf: &[u8]) -> Option<Vec<String>> {
    let buf = buf.strip_suffix(b"\0").unwrap_or(buf);
    (!buf.is_empty()).then(|| {
        buf.split(|&b| b == 0)
            .map(|s| String::from_utf8_lossy(s).into_owned())
            .collect()
    })
}

/// The parent pid and the start time (clock ticks after boot) in
/// `/proc/<pid>/stat`. The name before them is in parentheses and may hold
/// spaces and parentheses itself.
fn parse_stat(stat: &str) -> Option<(i32, u64)> {
    let mut fields = stat.rsplit_once(')')?.1.split_ascii_whitespace();
    // After the name come the state (field 3), the parent (4) and, 17
    // fields later, the start time (22).
    let parent = fields.nth(1)?.parse().ok()?;
    let started = fields.nth(17)?.parse().ok()?;
    Some((parent, started))
}

fn stat(pid: i32) -> Option<(i32, u64)> {
    parse_stat(&String::from_utf8_lossy(&read(pid, "stat")?))
}

/// When the system booted, in seconds since the epoch.
fn parse_boot_time(stat: &str) -> Option<u64> {
    stat.lines()
        .find_map(|l| l.strip_prefix("btime "))?
        .trim()
        .parse()
        .ok()
}

pub fn process_start(pid: i32) -> Option<SystemTime> {
    let (_, ticks) = stat(pid)?;
    let boot = parse_boot_time(&std::fs::read_to_string("/proc/stat").ok()?)?;
    // SAFETY: sysconf has no preconditions.
    let per_second = u64::try_from(unsafe { libc::sysconf(libc::_SC_CLK_TCK) })
        .ok()
        .filter(|&n| n > 0)?;
    let since_boot = Duration::from_millis(ticks.saturating_mul(1000) / per_second);
    Some(UNIX_EPOCH + Duration::from_secs(boot) + since_boot)
}

/// A process's children, oldest pid first.
pub fn children(pid: i32) -> Vec<i32> {
    let mut pids = listed_children(pid).unwrap_or_else(|| {
        ids("/proc")
            .filter(|&p| stat(p).is_some_and(|(parent, _)| parent == pid))
            .collect()
    });
    pids.sort_unstable();
    pids
}

/// The kernel's own list, kept per thread. `None` when it was built without
/// one (`CONFIG_PROC_CHILDREN`).
fn listed_children(pid: i32) -> Option<Vec<i32>> {
    let mut pids = Vec::new();
    let tasks = format!("/proc/{pid}/task");
    for thread in ids(&tasks) {
        match std::fs::read_to_string(format!("{tasks}/{thread}/children")) {
            Ok(list) => pids.extend(
                list.split_ascii_whitespace()
                    .filter_map(|p| p.parse::<i32>().ok()),
            ),
            // The thread ended meanwhile.
            Err(_) if !std::fs::exists(format!("{tasks}/{thread}")).unwrap_or(false) => {}
            Err(_) => return None,
        }
    }
    Some(pids)
}

/// The TCP ports the processes listen on, as (port, pid), by port.
pub fn listening_ports(pids: &[i32]) -> Vec<(u16, i32)> {
    let sockets = listening_sockets();
    if sockets.is_empty() {
        return Vec::new();
    }
    let mut ports = Vec::new();
    let mut seen = HashSet::new();
    for &pid in pids {
        // Another user's descriptors can't be read; it's left out.
        for fd in ids(&format!("/proc/{pid}/fd")) {
            let port = std::fs::read_link(format!("/proc/{pid}/fd/{fd}"))
                .ok()
                .and_then(|link| socket_inode(link.to_str()?))
                .and_then(|inode| sockets.get(&inode));
            if let Some(&port) = port
                && seen.insert(port)
            {
                ports.push((port, pid));
            }
        }
    }
    ports.sort_unstable();
    ports
}

/// Every process of the current user.
pub fn own_processes() -> Vec<i32> {
    use std::os::unix::fs::MetadataExt as _;
    // SAFETY: getuid has no preconditions.
    let uid = unsafe { libc::getuid() };
    ids("/proc")
        .filter(|pid| std::fs::metadata(format!("/proc/{pid}")).is_ok_and(|m| m.uid() == uid))
        .collect()
}

/// `socket:[12345]`, what a socket's descriptor links to.
fn socket_inode(link: &str) -> Option<u64> {
    link.strip_prefix("socket:[")?
        .strip_suffix(']')?
        .parse()
        .ok()
}

/// Listening TCP sockets: their inode and port.
fn listening_sockets() -> HashMap<u64, u16> {
    ["/proc/net/tcp", "/proc/net/tcp6"]
        .iter()
        .filter_map(|f| std::fs::read_to_string(f).ok())
        .flat_map(|table| parse_tcp(&table))
        .collect()
}

fn parse_tcp(table: &str) -> Vec<(u64, u16)> {
    const LISTEN: &str = "0A";
    table
        .lines()
        .skip(1)
        .filter_map(|line| {
            let fields: Vec<&str> = line.split_ascii_whitespace().collect();
            let (_, port) = fields.get(1)?.rsplit_once(':')?;
            if *fields.get(3)? != LISTEN {
                return None;
            }
            Some((
                fields.get(9)?.parse().ok()?,
                u16::from_str_radix(port, 16).ok()?,
            ))
        })
        .collect()
}

/// Memory this process has to itself, plus its share of what it shares
/// with others, in bytes.
pub fn memory_footprint() -> Option<u64> {
    parse_pss(&std::fs::read_to_string("/proc/self/smaps_rollup").ok()?)
}

fn parse_pss(rollup: &str) -> Option<u64> {
    let kib: u64 = rollup
        .lines()
        .find_map(|l| l.strip_prefix("Pss:"))?
        .trim()
        .strip_suffix("kB")?
        .trim()
        .parse()
        .ok()?;
    Some(kib * 1024)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn me() -> i32 {
        std::process::id() as i32
    }

    #[test]
    fn stat_with_an_awkward_name() {
        let line = "42 (a) (b c) S 7 42 42 0 -1 4194304 1 2 3 4 5 6 7 8 20 0 1 0 98765 1 2";
        assert_eq!(parse_stat(line), Some((7, 98765)));
        assert_eq!(parse_stat("42 (cut"), None);
    }

    #[test]
    fn arguments() {
        assert_eq!(
            parse_cmdline(b"ssh\0-p\0\x32\x32\0box\0").unwrap(),
            ["ssh", "-p", "22", "box"]
        );
        assert_eq!(parse_cmdline(b"sh\0-c\0\0").unwrap(), ["sh", "-c", ""]);
        assert_eq!(parse_cmdline(b""), None);
    }

    #[test]
    fn listening_rows_only() {
        let table = "  sl  local_address rem_address   st tx_queue rx_queue tr tm->when retrnsmt   uid  timeout inode\n\
   0: 0100007F:1F90 00000000:0000 0A 00000000:00000000 00:00000000 00000000  1000        0 5511 1 0\n\
   1: 0100007F:1F91 0100007F:C350 01 00000000:00000000 00:00000000 00000000  1000        0 5512 1 0\n";
        assert_eq!(parse_tcp(table), [(5511, 8080)]);
        assert_eq!(socket_inode("socket:[5511]"), Some(5511));
        assert_eq!(socket_inode("/dev/null"), None);
    }

    #[test]
    fn system_files() {
        assert_eq!(
            parse_boot_time("cpu 1 2\nbtime 1700000000\n"),
            Some(1_700_000_000)
        );
        assert_eq!(parse_pss("Rss:  9 kB\nPss:       2 kB\n"), Some(2048));
        assert!(memory_footprint().is_some_and(|b| b > 0));
    }

    #[test]
    fn this_process() {
        assert!(process_name(me()).is_some());
        assert_eq!(process_cwd(me()), std::env::current_dir().ok());
        assert_eq!(
            process_args(me()).unwrap(),
            std::env::args().collect::<Vec<_>>()
        );
        assert!(own_processes().contains(&me()));
        let age = SystemTime::now().duration_since(process_start(me()).unwrap());
        // The boot time is in whole seconds, so it may round into the future.
        assert!(age.is_err() || age.is_ok_and(|a| a < Duration::from_secs(600)));
    }

    #[test]
    fn a_child_and_its_long_name() {
        let dir = std::env::temp_dir().join(format!("motty-proc-{}", me()));
        std::fs::create_dir_all(&dir).unwrap();
        let program = dir.join("a-name-longer-than-comm");
        std::os::unix::fs::symlink("/bin/sleep", &program).unwrap();
        let mut child = std::process::Command::new(&program)
            .arg("30")
            .spawn()
            .unwrap();
        let pid = child.id() as i32;
        let found = children(me());
        // The kernel sets the short name a moment before the arguments.
        for _ in 0..100 {
            if process_args(pid).is_some() {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        let name = process_name(pid);
        child.kill().unwrap();
        child.wait().unwrap();
        std::fs::remove_dir_all(&dir).unwrap();
        assert!(found.contains(&pid));
        assert_eq!(name.as_deref(), Some("a-name-longer-than-comm"));
    }

    #[test]
    fn an_open_port() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        assert!(listening_ports(&[me()]).contains(&(port, me())));
        drop(listener);
        assert!(!listening_ports(&[me()]).contains(&(port, me())));
    }
}
