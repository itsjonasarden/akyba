//! The dev servers a pane runs: TCP ports listening on this Mac (on loopback, or on every
//! address), opened by a process under the pane's shell. The phone opens them through Akyba's
//! tailnet, so a `localhost:5173` link in the conversation works there.

use std::collections::{HashMap, HashSet};

/// What `lsof -nP -iTCP -sTCP:LISTEN -F pn` lists, as (process, port): sockets listening on
/// loopback or on every address only, so one bound to a LAN address isn't offered.
pub fn listening(lsof: &str) -> Vec<(u32, u16)> {
    let mut found = Vec::new();
    let mut process = None;
    for line in lsof.lines() {
        if let Some(pid) = line.strip_prefix('p') {
            process = pid.trim().parse().ok();
        } else if let (Some(name), Some(pid)) = (line.strip_prefix('n'), process)
            && let Some((host, port)) = name.rsplit_once(':')
            && let Ok(port) = port.parse::<u16>()
            && matches!(host, "*" | "127.0.0.1" | "[::1]" | "localhost" | "0.0.0.0" | "[::]")
        {
            found.push((pid, port));
        }
    }
    found
}

/// The processes under `root` (itself included), from `ps -Ao pid=,ppid=`.
pub fn descendants(ps: &str, root: u32) -> HashSet<u32> {
    let mut children: HashMap<u32, Vec<u32>> = HashMap::new();
    for line in ps.lines() {
        let mut numbers = line.split_whitespace().filter_map(|word| word.parse::<u32>().ok());
        if let (Some(pid), Some(parent)) = (numbers.next(), numbers.next()) {
            children.entry(parent).or_default().push(pid);
        }
    }
    let mut found = HashSet::from([root]);
    let mut next = vec![root];
    while let Some(pid) = next.pop() {
        for &child in children.get(&pid).into_iter().flatten() {
            if found.insert(child) {
                next.push(child);
            }
        }
    }
    found
}

/// The ports, lowest first, that processes in `tree` listen on; `skip` (Akyba's own) left out.
pub fn ports_of<S: std::hash::BuildHasher>(listening: &[(u32, u16)], tree: &HashSet<u32, S>, skip: u16) -> Vec<u16> {
    let mut ports: Vec<u16> =
        listening.iter().filter(|(pid, port)| tree.contains(pid) && *port != skip).map(|(_, port)| *port).collect();
    ports.sort_unstable();
    ports.dedup();
    ports
}

/// Where a phone opens a port: the Mac's tailnet name, the same port.
pub fn url(host: &str, port: u16) -> String {
    format!("http://{}:{port}", host.trim_end_matches('.'))
}

#[cfg(test)]
mod tests {
    use super::*;

    const LSOF: &str = "p501\nf22\nn127.0.0.1:5173\nf23\nn[::1]:5173\np502\nf9\nn*:3000\np777\nf4\nn192.168.1.20:8080\np900\nf5\nn127.0.0.1:7377\np901\nf6\nn*:4000\n";
    const PS: &str = "  100     1\n  200   100\n  501   200\n  502   501\n  900     1\n  901     1\n";

    #[test]
    fn finds_the_ports_a_panes_processes_listen_on() {
        let listening = listening(LSOF);
        assert!(!listening.contains(&(777, 8080)), "a LAN address isn't offered");
        let tree = descendants(PS, 100);
        assert_eq!(tree, HashSet::from([100, 200, 501, 502]));
        assert_eq!(ports_of(&listening, &tree, 7377), [3000, 5173], "another pane's 4000 isn't here");
        assert_eq!(ports_of(&listening, &descendants(PS, 900), 7377), Vec::<u16>::new(), "Akyba's own port");
        assert_eq!(url("akyba-sam-s-macbook.acme.ts.net.", 5173), "http://akyba-sam-s-macbook.acme.ts.net:5173");
    }
}
