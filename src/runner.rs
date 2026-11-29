//! `voxelport-agent run`: keeps the tunnels the website asks for running, and reports back. The website decides what
//! should run; the agent checks it again here (private addresses only, refused ports), because it is this computer
//! that would be exposed.

use std::collections::{BTreeMap, HashMap};
use std::net::IpAddr;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use voxelport_core::identity::load_or_create_token;
use voxelport_core::secrets;
use voxelport_core::tunnel::{StartParams, Tunnel, TunnelEvent};

use crate::cloud::{Cloud, CloudError};
use crate::online;
use crate::public::load_address;

const REPORT_EVERY: Duration = Duration::from_secs(3);
/// The website calls an agent offline after a minute without hearing from it.
const HEARTBEAT: Duration = Duration::from_secs(20);
const LINES_KEPT: usize = 50;
const REFUSED_PORTS: [u16; 24] = [21, 22, 23, 25, 110, 135, 137, 138, 139, 143, 445, 1433, 1521, 3306, 3389, 5432, 5900, 5901, 5985, 5986, 6379, 9200, 11211, 27017];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Wanted {
    pub id: u64,
    pub name: String,
    pub kind: String,
    pub local_ip: String,
    pub local_port: u16,
    pub region: String,
    pub enabled: bool,
    pub blocked: Option<String>,
}

pub fn parse_wanted(sync: &Value) -> Vec<Wanted> {
    sync["tunnels"].as_array().into_iter().flatten().filter_map(|t| {
        let text = |k: &str| t[k].as_str().unwrap_or_default().chars().filter(|c| !c.is_control()).take(100).collect::<String>();
        Some(Wanted {
            id: t["id"].as_u64()?,
            name: text("name"),
            kind: text("type"),
            local_ip: text("localIp"),
            local_port: t["localPort"].as_u64().and_then(|p| u16::try_from(p).ok()).filter(|p| *p != 0)?,
            region: text("region"),
            enabled: t["enabled"] == true,
            blocked: t["blocked"].as_str().map(String::from),
        })
    }).take(16).collect()
}

fn private(ip: &IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => v4.is_loopback() || v4.is_private(),
        IpAddr::V6(v6) => v6.is_loopback(),
    }
}

/// How to run one tunnel, or why it must not run.
pub fn params(wanted: &Wanted) -> Result<StartParams, String> {
    if let Some(why) = &wanted.blocked {
        return Err(why.clone());
    }
    let ip: IpAddr = wanted.local_ip.parse().ok().filter(private).ok_or_else(|| format!("{} is not an address on this computer or your network.", wanted.local_ip))?;
    let port = wanted.local_port;
    let custom = matches!(wanted.kind.as_str(), "tcp" | "udp" | "both");
    if custom && REFUSED_PORTS.contains(&port) {
        return Err(format!("Port {port} is not forwarded for other games."));
    }
    let (tcp, udp) = match wanted.kind.as_str() {
        "minecraft-java" | "tcp" => (port, None),
        "udp" => (0, Some(port)), // nothing listens on port 0, so TCP connections are simply closed
        "both" | "minecraft-bedrock" => (port, Some(port)),
        other => return Err(format!("This agent does not know the tunnel type \"{other}\". Update the agent.")),
    };
    Ok(StartParams { local_port: tcp, udp_port: udp, local_host: Some(ip), client: Some(format!("agent/{}", env!("CARGO_PKG_VERSION"))), ..Default::default() })
}

#[derive(Debug, PartialEq, Eq)]
pub enum Action {
    Stop(u64),
    Start(Wanted),
}

/// What to change so that what runs matches what is wanted. A tunnel that changed in a way that matters is restarted.
pub fn plan(running: &HashMap<u64, Wanted>, wanted: &[Wanted]) -> Vec<Action> {
    let on: BTreeMap<u64, &Wanted> = wanted.iter().filter(|w| w.enabled && w.blocked.is_none()).map(|w| (w.id, w)).collect();
    let same = |a: &Wanted, b: &Wanted| (&a.kind, &a.local_ip, a.local_port, &a.region) == (&b.kind, &b.local_ip, b.local_port, &b.region);
    let mut ids: Vec<&u64> = running.keys().collect();
    ids.sort();
    let mut actions: Vec<Action> = ids.into_iter().filter(|id| !on.get(id).is_some_and(|w| same(w, &running[id]))).map(|id| Action::Stop(*id)).collect();
    actions.extend(on.values().filter(|w| !running.get(&w.id).is_some_and(|r| same(r, w))).map(|w| Action::Start((*w).clone())));
    actions
}

#[derive(Default)]
struct Status {
    state: &'static str,
    address: Option<String>,
    lines: Vec<String>,
}

struct Running {
    wanted: Wanted,
    tunnel: Tunnel,
    task: tokio::task::JoinHandle<()>,
}

enum Message {
    Event(u64, TunnelEvent, String),
    Sync(Value),
    Unlinked,
}

struct Agent {
    data: PathBuf,
    running: HashMap<u64, Running>,
    status: BTreeMap<u64, Status>,
    names: HashMap<u64, String>,
    changed: bool,
    events: tokio::sync::mpsc::UnboundedSender<Message>,
}

impl Agent {
    fn say(&mut self, id: u64, line: impl Into<String>) {
        let line = line.into();
        println!("[{}] {line}", self.names.get(&id).map(String::as_str).unwrap_or("?"));
        let lines = &mut self.status.entry(id).or_default().lines;
        lines.push(line);
        let extra = lines.len().saturating_sub(LINES_KEPT);
        lines.drain(..extra);
        self.changed = true;
    }

    fn set(&mut self, id: u64, state: &'static str, address: Option<String>) {
        let s = self.status.entry(id).or_default();
        if s.state != state || s.address != address {
            (s.state, s.address) = (state, address);
            self.changed = true;
        }
    }

    fn stop(&mut self, id: u64) {
        if let Some(r) = self.running.remove(&id) {
            r.tunnel.stop();
            r.task.abort();
            self.say(id, "Stopped.");
        }
    }

    async fn start(&mut self, wanted: Wanted) {
        let id = wanted.id;
        let mut start = match params(&wanted) {
            Ok(p) => p,
            Err(why) => {
                self.set(id, "blocked", None);
                self.say(id, why);
                return;
            }
        };
        // Each tunnel keeps its own identity, so its address stays the same from one start to the next.
        let own = self.data.join("web").join(id.to_string());
        if let Err(e) = std::fs::create_dir_all(&own) {
            self.set(id, "error", None);
            self.say(id, format!("Cannot write {}: {e}", own.display()));
            return;
        }
        start.token = load_or_create_token(&own, secrets::platform_secrets().as_ref()).token;
        self.set(id, "connecting", None);
        self.say(id, format!("Starting: {}:{}", wanted.local_ip, wanted.local_port));
        let region = if wanted.region == "auto" { "auto".to_string() } else { wanted.region.clone() };
        let route = online::route(region, load_address(&own).region).await;
        start.relay_urls = route.urls.clone();
        let (tunnel, mut events) = Tunnel::new();
        tunnel.start(start);
        let (tx, host) = (self.events.clone(), route.host.clone());
        let task = tokio::spawn(async move {
            while let Some(event) = events.recv().await {
                if tx.send(Message::Event(id, event, host.clone())).is_err() {
                    break;
                }
            }
        });
        self.running.insert(id, Running { wanted, tunnel, task });
    }

    async fn apply(&mut self, wanted: Vec<Wanted>) {
        for w in &wanted {
            self.names.insert(w.id, w.name.clone());
        }
        let current: HashMap<u64, Wanted> = self.running.iter().map(|(id, r)| (*id, r.wanted.clone())).collect();
        for action in plan(&current, &wanted) {
            match action {
                Action::Stop(id) => self.stop(id),
                Action::Start(w) => self.start(w).await,
            }
        }
        for w in &wanted {
            if let Some(why) = &w.blocked {
                if self.status.get(&w.id).map(|s| s.state) != Some("blocked") {
                    self.set(w.id, "blocked", None);
                    self.say(w.id, why.clone());
                }
            } else if !w.enabled {
                self.set(w.id, "off", None);
            }
        }
        // Forget tunnels that were deleted.
        self.status.retain(|id, _| wanted.iter().any(|w| w.id == *id));
    }

    fn event(&mut self, id: u64, event: TunnelEvent, host: &str) {
        if !self.running.contains_key(&id) {
            return;
        }
        match event {
            TunnelEvent::Assigned { port, .. } => {
                let address = format!("{host}:{port}");
                self.set(id, "online", Some(address.clone()));
                self.say(id, format!("Online at {address}"));
            }
            TunnelEvent::Status("connecting" | "reconnecting") => self.set(id, "connecting", None),
            TunnelEvent::Log(line) => self.say(id, line),
            TunnelEvent::Error(e) | TunnelEvent::UdpError(e) => self.say(id, e),
            TunnelEvent::Notice { message, .. } if !message.is_empty() => self.say(id, message),
            TunnelEvent::Stopped => {
                self.running.remove(&id);
                self.set(id, "error", None);
                self.say(id, "The tunnel stopped.");
            }
            _ => {}
        }
    }

    /// What to send, taking the log lines gathered since last time.
    fn report(&mut self) -> Value {
        self.changed = false;
        let tunnels: Vec<Value> = self.status.iter_mut().map(|(id, s)| {
            json!({ "id": id, "state": if s.state.is_empty() { "waiting" } else { s.state }, "address": s.address, "lines": std::mem::take(&mut s.lines) })
        }).collect();
        json!({ "version": env!("CARGO_PKG_VERSION"), "tunnels": tunnels })
    }
}

/// Runs until the agent is unlinked on the website, or interrupted.
pub async fn run(data: &Path, cloud: Cloud) -> Result<(), String> {
    let (tx, mut messages) = tokio::sync::mpsc::unbounded_channel();
    let (sync_cloud, sync_tx) = (cloud.clone(), tx.clone());
    // The long poll runs on its own thread: it blocks for up to half a minute at a time.
    std::thread::spawn(move || {
        let mut revision = String::new();
        loop {
            match sync_cloud.sync(&revision) {
                Ok(state) => {
                    let next = state["revision"].as_str().unwrap_or_default().to_string();
                    if next != revision {
                        revision = next;
                        if sync_tx.send(Message::Sync(state)).is_err() {
                            return;
                        }
                    } else {
                        std::thread::sleep(Duration::from_millis(500));
                    }
                }
                Err(CloudError::Unlinked) => {
                    let _ = sync_tx.send(Message::Unlinked);
                    return;
                }
                Err(CloudError::Other(e)) => {
                    eprintln!("Cannot reach VoxelPort ({e}). Trying again shortly.");
                    std::thread::sleep(Duration::from_secs(10));
                }
            }
        }
    });

    let mut agent = Agent { data: data.to_path_buf(), running: HashMap::new(), status: BTreeMap::new(), names: HashMap::new(), changed: false, events: tx };
    let mut tick = tokio::time::interval(REPORT_EVERY);
    let mut reported = Instant::now();
    println!("Agent running. Create tunnels on https://web.voxelport.in. Press Ctrl+C to stop.");
    loop {
        tokio::select! {
            message = messages.recv() => match message {
                Some(Message::Sync(state)) => agent.apply(parse_wanted(&state)).await,
                Some(Message::Event(id, event, host)) => agent.event(id, event, &host),
                Some(Message::Unlinked) | None => break,
            },
            _ = tick.tick() => {
                if agent.changed || reported.elapsed() >= HEARTBEAT {
                    reported = Instant::now();
                    let (body, cloud) = (agent.report(), cloud.clone());
                    tokio::task::spawn_blocking(move || {
                        if let Err(CloudError::Other(e)) = cloud.report(&body) {
                            eprintln!("Could not report to VoxelPort: {e}");
                        }
                    });
                }
            }
            _ = tokio::signal::ctrl_c() => {
                let ids: Vec<u64> = agent.running.keys().copied().collect();
                ids.into_iter().for_each(|id| agent.stop(id));
                return Ok(());
            }
        }
    }
    Err("This agent was removed on the website. Run it again to link it.".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wanted(id: u64, kind: &str, port: u16) -> Wanted {
        Wanted { id, name: format!("t{id}"), kind: kind.into(), local_ip: "127.0.0.1".into(), local_port: port, region: "auto".into(), enabled: true, blocked: None }
    }

    #[test]
    fn the_website_s_list_is_read_and_nonsense_is_left_out() {
        let sync = json!({ "tunnels": [
            { "id": 1, "name": "SMP\u{1b}[31m", "type": "tcp", "localIp": "192.168.1.5", "localPort": 7777, "region": "eu", "enabled": true, "blocked": null },
            { "id": 2, "type": "tcp", "localPort": 0 },
            { "name": "no id", "localPort": 5 }
        ] });
        let list = parse_wanted(&sync);
        assert_eq!(list.len(), 1);
        assert_eq!((list[0].name.as_str(), list[0].local_ip.as_str(), list[0].local_port, list[0].enabled), ("SMP[31m", "192.168.1.5", 7777, true));
    }

    #[test]
    fn each_type_forwards_the_right_protocols() {
        let ports = |kind: &str| params(&wanted(1, kind, 7000)).map(|p| (p.local_port, p.udp_port)).unwrap();
        assert_eq!(ports("minecraft-java"), (7000, None));
        assert_eq!(ports("tcp"), (7000, None));
        assert_eq!(ports("udp"), (0, Some(7000)));
        assert_eq!(ports("both"), (7000, Some(7000)));
        assert_eq!(ports("minecraft-bedrock"), (7000, Some(7000)));
        assert!(params(&wanted(1, "icmp", 7000)).is_err());
    }

    #[test]
    fn the_agent_refuses_what_could_expose_more_than_a_game() {
        for ip in ["8.8.8.8", "169.254.169.254", "example.com", ""] {
            let mut w = wanted(1, "tcp", 7000);
            w.local_ip = ip.into();
            assert!(params(&w).is_err(), "{ip}");
        }
        let mut lan = wanted(1, "tcp", 7000);
        lan.local_ip = "10.1.2.3".into();
        assert!(params(&lan).is_ok());
        assert!(params(&wanted(1, "tcp", 3389)).is_err());
        assert!(params(&wanted(1, "minecraft-java", 25)).is_ok(), "the port list is for other games");
        let mut blocked = wanted(1, "tcp", 7000);
        blocked.blocked = Some("needs Supporter".into());
        assert_eq!(params(&blocked).unwrap_err(), "needs Supporter");
    }

    #[test]
    fn only_what_changed_is_stopped_or_started() {
        let running: HashMap<u64, Wanted> = [(1, wanted(1, "tcp", 1000)), (2, wanted(2, "tcp", 2000)), (3, wanted(3, "tcp", 3000)), (4, wanted(4, "tcp", 4000))].into();
        let mut renamed = wanted(1, "tcp", 1000);
        renamed.name = "new name".into();
        let moved = wanted(2, "tcp", 2001);
        let mut off = wanted(3, "tcp", 3000);
        off.enabled = false;
        let fresh = wanted(5, "udp", 5000);

        let actions = plan(&running, &[renamed, moved.clone(), off, fresh.clone()]);

        assert_eq!(actions, vec![Action::Stop(2), Action::Stop(3), Action::Stop(4), Action::Start(moved), Action::Start(fresh)]);
    }
}
