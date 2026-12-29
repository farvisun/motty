//! The TCP ports programs listen on: a tab's own, and the rest of the
//! user's. macOS answers through `lsof`; Linux through `/proc`.

#[cfg(target_os = "linux")]
pub use linux::{listening_ports, other_listening_ports};
#[cfg(target_os = "macos")]
pub use mac::{listening_ports, other_listening_ports};

#[cfg(target_os = "macos")]
mod mac {
    /// TCP ports the processes listen on, as (port, pid).
    pub fn listening_ports(pids: &[i32]) -> Vec<(u16, i32)> {
        let list = pids
            .iter()
            .map(|p| p.to_string())
            .collect::<Vec<_>>()
            .join(",");
        let Ok(out) = std::process::Command::new("/usr/sbin/lsof")
            .args(["-nP", "-a", "-iTCP", "-sTCP:LISTEN", "-Fpn", "-p", &list])
            .output()
        else {
            return Vec::new();
        };
        parse_lsof(&String::from_utf8_lossy(&out.stdout))
    }

    /// The current user's other listening TCP ports, with their process
    /// names: Shell › Ports' Other group. Root-owned system services, Motty
    /// itself and `listed` are left out. Nothing is connected to.
    pub fn other_listening_ports(listed: &[i32]) -> Vec<(u16, String)> {
        // SAFETY: getuid has no preconditions.
        let uid = unsafe { libc::getuid() }.to_string();
        let Ok(out) = std::process::Command::new("/usr/sbin/lsof")
            .args(["-nP", "-a", "-iTCP", "-sTCP:LISTEN", "-Fpcn", "-u", &uid])
            .output()
        else {
            return Vec::new();
        };
        let me = std::process::id() as i32;
        parse_lsof_named(&String::from_utf8_lossy(&out.stdout))
            .into_iter()
            .filter(|(_, pid, _)| *pid != me && !listed.contains(pid) && !system_process(*pid))
            .map(|(port, _, name)| (port, name))
            .collect()
    }

    /// A macOS service (AirPlay's ControlCenter and the like), by where its
    /// executable is.
    fn system_process(pid: i32) -> bool {
        let mut buf = vec![0u8; libc::PROC_PIDPATHINFO_MAXSIZE as usize];
        // SAFETY: the buffer is as large as the call is told it is.
        let n = unsafe { libc::proc_pidpath(pid, buf.as_mut_ptr().cast(), buf.len() as u32) };
        if n <= 0 {
            return true;
        }
        let path = String::from_utf8_lossy(&buf[..n as usize]);
        ["/System/", "/usr/libexec/", "/usr/sbin/", "/sbin/"]
            .iter()
            .any(|p| path.starts_with(p))
    }

    fn parse_lsof_named(out: &str) -> Vec<(u16, i32, String)> {
        let mut pid = 0;
        let mut name = String::new();
        let mut ports: Vec<(u16, i32, String)> = Vec::new();
        for line in out.lines() {
            if let Some(p) = line.strip_prefix('p') {
                pid = p.parse().unwrap_or(0);
            } else if let Some(c) = line.strip_prefix('c') {
                name = c.to_owned();
            } else if let Some(addr) = line.strip_prefix('n')
                && let Some(port) = addr.rsplit(':').next().and_then(|p| p.parse::<u16>().ok())
                && !ports.iter().any(|(p, _, _)| *p == port)
            {
                ports.push((port, pid, name.clone()));
            }
        }
        ports.sort_unstable();
        ports
    }

    fn parse_lsof(out: &str) -> Vec<(u16, i32)> {
        let mut pid = 0;
        let mut ports = Vec::new();
        for line in out.lines() {
            if let Some(p) = line.strip_prefix('p') {
                pid = p.parse().unwrap_or(0);
            } else if let Some(addr) = line.strip_prefix('n')
                && let Some(port) = addr.rsplit(':').next().and_then(|p| p.parse::<u16>().ok())
                && !ports.iter().any(|&(p, _)| p == port)
            {
                ports.push((port, pid));
            }
        }
        ports.sort_unstable();
        ports
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn reads_lsof_names() {
            let out = "p664\ncControlCenter\nf9\nn*:7000\nf10\nn*:7000\np900\ncnode\nf3\nn127.0.0.1:5173\n";
            assert_eq!(
                parse_lsof_named(out),
                vec![
                    (5173, 900, "node".to_owned()),
                    (7000, 664, "ControlCenter".to_owned())
                ]
            );
        }

        #[test]
        fn reads_lsof_ports() {
            let out = "p100\nf5\nn*:3000\nf6\nn[::1]:3000\np200\nf7\nn127.0.0.1:5173\n";
            assert_eq!(parse_lsof(out), [(3000, 100), (5173, 200)]);
        }
    }
}

#[cfg(target_os = "linux")]
mod linux {
    use motty_term::linux;
    /// TCP ports the processes listen on, as (port, pid).
    pub use motty_term::linux::listening_ports;

    /// The current user's other listening TCP ports, with their process
    /// names. Motty itself and `listed` are left out.
    pub fn other_listening_ports(listed: &[i32]) -> Vec<(u16, String)> {
        let me = std::process::id() as i32;
        let mut pids = linux::own_processes();
        pids.retain(|pid| *pid != me && !listed.contains(pid));
        listening_ports(&pids)
            .into_iter()
            .filter_map(|(port, pid)| Some((port, linux::process_name(pid)?)))
            .collect()
    }
}

#[cfg(not(any(target_os = "macos", target_os = "linux")))]
pub fn listening_ports(_: &[i32]) -> Vec<(u16, i32)> {
    Vec::new()
}

#[cfg(not(any(target_os = "macos", target_os = "linux")))]
pub fn other_listening_ports(_: &[i32]) -> Vec<(u16, String)> {
    Vec::new()
}
