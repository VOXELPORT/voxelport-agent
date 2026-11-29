//! The commands, and what is said on standard output and understood on standard input. This is the agreement host
//! apps rely on (protocol 1): within it, events, fields and options are only ever added.

use std::io::{BufRead, Write};
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::json;
use voxelport_core::bedrock::{jvm_args, BedrockOptions};
use voxelport_core::bedrock_endpoint::{read_bedrock_endpoint, remember_bedrock_endpoint, Endpoint};
use voxelport_core::identity::{load_or_create_token, short_id};
use voxelport_core::tunnel::TunnelEvent;
use voxelport_core::secrets;

use crate::online::{self, Online};
use crate::public::{load_address, Ports, Public, Signal};

const RECHECK: Duration = Duration::from_secs(300);

#[derive(Debug, Clone)]
pub struct Options {
    /// Which server this is, as the other program knows it: each one keeps its own identity, and so its own address.
    pub server: String,
    pub ports: Ports,
    /// A relay region, or `auto` for the quickest one.
    pub region: String,
    /// Use the identity the account is linked to, so its perks apply. One server at a time can.
    pub primary: bool,
}

impl Options {
    pub fn parse(args: &[&str]) -> Result<Self, String> {
        let (mut server, mut java, mut udp, mut bds, mut region) = (None, None, None, false, "auto");
        let (mut primary, mut voice, mut protocol) = (false, None, None);
        let mut args = args.iter();
        while let Some(&arg) = args.next() {
            let mut value = || args.next().copied().ok_or(format!("{arg} needs a value"));
            let port = |v: &str| v.parse::<u16>().ok().filter(|p| *p != 0).ok_or(format!("{v} is not a port"));
            match arg {
                "--server" => server = Some(value()?.to_string()),
                "--port" => java = Some(port(value()?)?),
                "--bedrock-port" => udp = Some(port(value()?)?),
                "--bedrock-server" => bds = true,
                "--region" => region = value()?,
                "--primary" => primary = true,
                "--protocol" => protocol = Some(value()?),
                "--voice-port" => voice = Some(port(value()?)?),
                other => return Err(format!("unknown option {other}")),
            }
        }
        let server = server.ok_or("--server <name> is needed")?;
        if server.is_empty() || server.len() > 64 || !server.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_') {
            return Err("the server name may only use letters, digits, - and _ (64 at most)".into());
        }
        let java = java.ok_or("--port <number> is needed")?;
        if protocol.is_some() && (bds || udp.is_some()) {
            return Err("--protocol is for forwarding any game: leave out the Bedrock options".into());
        }
        let ports = if let Some(protocol) = protocol {
            // Nothing listens on port 0, so with udp alone every TCP connection is simply closed.
            let (tcp, udp) = match protocol {
                "tcp" => (java, None),
                "udp" => (0, Some(java)),
                "both" => (java, Some(java)),
                other => return Err(format!("{other} is not a protocol: use tcp, udp or both")),
            };
            Ports { java: tcp, udp, separate_bedrock: false, voice }
        } else if bds { Ports { java, udp: Some(java), separate_bedrock: false, voice } } else { Ports { java, udp, separate_bedrock: true, voice } };
        if region != "auto" && !voxelport_core::regions::is_region(region) {
            return Err(format!("{region} is not a region: use auto, in, eu or la"));
        }
        Ok(Self { server, ports, region: region.to_string(), primary })
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum Command {
    Stop,
    Claim(String),
    Release,
    Paste { port: u16, path: String },
    Bad(String),
    Nothing,
}

/// One line from the other program. A pasted address is only accepted for the sign-in that is waiting.
pub fn command(sign_in_url: Option<&str>, line: &str) -> Command {
    match line.trim() {
        "" => Command::Nothing,
        "stop" => Command::Stop,
        "release" => Command::Release,
        claim if claim == "claim" || claim.starts_with("claim ") => {
            let name = claim.strip_prefix("claim").unwrap_or_default().trim().to_lowercase();
            let plain = !name.is_empty() && name.len() <= 32 && !name.starts_with('-') && !name.ends_with('-') && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '-');
            if plain { Command::Claim(name) } else { Command::Bad("An address name uses letters, digits and -.".into()) }
        }
        pasted => match sign_in_url.ok_or("No sign-in is waiting.").and_then(|start| crate::callback::callback(start, pasted)) {
            Ok((port, path)) => Command::Paste { port, path },
            Err(e) => Command::Bad(e.to_string()),
        },
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AccountCommand {
    Status,
    SignIn,
    SignOut,
}

impl AccountCommand {
    pub fn parse(args: &[&str]) -> Result<Self, String> {
        match args {
            ["status"] => Ok(Self::Status),
            ["sign-in"] => Ok(Self::SignIn),
            ["sign-out"] => Ok(Self::SignOut),
            _ => Err("account takes one of: status, sign-in, sign-out".into()),
        }
    }
}

/// Raised only for a change that older host apps could not live with.
pub const PROTOCOL: u32 = 1;

pub enum Event {
    Hello,
    Rank(Option<String>),
    Voice(Option<(String, u16)>),
    Name { name: String, address: String },
    LaunchArgs(Vec<String>),
    /// `id` is the VoxelPort ID of the account's identity: what a supporter role is given to.
    Account { signed_in: bool, allowed: bool, name: Option<String>, id: String, rank: Option<String> },
    Status(&'static str),
    SignIn(String),
    Online { address: String, bedrock: Option<(String, u16)> },
    Log(String),
    Error(String),
}

impl Event {
    pub fn line(&self) -> String {
        match self {
            Event::Hello => json!({ "event": "hello", "protocol": PROTOCOL, "version": env!("CARGO_PKG_VERSION") }),
            Event::Rank(rank) => json!({ "event": "rank", "rank": rank }),
            Event::Voice(voice) => json!({ "event": "voice", "voice": voice.as_ref().map(|(host, port)| json!({ "host": host, "port": port })) }),
            Event::Name { name, address } => json!({ "event": "name", "name": name, "address": address }),
            Event::LaunchArgs(args) => json!({ "event": "launch_args", "args": args }),
            Event::Account { signed_in, allowed, name, id, rank } => json!({ "event": "account", "signed_in": signed_in, "allowed": allowed, "name": name, "id": id, "rank": rank }),
            Event::Status(state) => json!({ "event": "status", "state": state }),
            Event::SignIn(url) => json!({ "event": "sign_in", "url": url }),
            Event::Online { address, bedrock } => json!({ "event": "online", "address": address, "bedrock": bedrock.as_ref().map(|(host, port)| json!({ "host": host, "port": port })) }),
            Event::Log(message) => json!({ "event": "log", "message": message }),
            Event::Error(message) => json!({ "event": "error", "message": message }),
        }
        .to_string()
    }
}

/// A closed pipe means the other program is gone; the closed standard input then ends the loop.
pub fn emit(e: Event) {
    let mut out = std::io::stdout().lock();
    let _ = writeln!(out, "{}", e.line()).and_then(|()| out.flush());
}

/// Where this server's files are and which identity it uses. The account's own identity carries its supporter perks;
/// the others are separate, because the relay drops an older connection that uses the same one.
pub fn identity(data: &Path, server: &str, primary: bool) -> Result<(std::path::PathBuf, String), String> {
    let own = if primary { data.to_path_buf() } else { data.join("shared").join(server) };
    std::fs::create_dir_all(&own).map_err(|e| format!("Cannot use {}: {e}", own.display()))?;
    let token = load_or_create_token(&own, secrets::platform_secrets().as_ref()).token;
    Ok((own, token))
}

/// What Java must be started with for Geyser to work through the relay: where to listen, and the public address the
/// relay gave this server last time, once it has.
pub fn launch_args(data: &Path, server: &str, primary: bool, bedrock_port: u16) -> Result<Vec<String>, String> {
    let (own, token) = identity(data, server, primary)?;
    let public = read_bedrock_endpoint(&own, server, &token).map(|e| (e.public_host, e.public_port));
    jvm_args(&BedrockOptions { local_port: bedrock_port, public }).map_err(|e| e.to_string())
}

pub fn print_launch_args(data: &Path, args: &[&str]) -> Result<(), String> {
    let options = Options::parse(args)?;
    let port = options.ports.udp.filter(|_| options.ports.separate_bedrock).ok_or("--bedrock-port <number> is needed")?;
    emit(Event::LaunchArgs(launch_args(data, &options.server, options.primary, port)?));
    Ok(())
}

/// Lines from the other program. The channel closes when its end of standard input does.
fn input_lines() -> tokio::sync::mpsc::UnboundedReceiver<String> {
    let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
    std::thread::spawn(move || {
        for line in std::io::stdin().lock().lines().map_while(Result::ok) {
            if tx.send(line).is_err() {
                return;
            }
        }
    });
    rx
}

/// The account, which reports the sign-in address when a sign-in starts, and remembers it for a pasted answer.
async fn connect(data: &Path) -> (Online, Arc<Mutex<Option<String>>>) {
    let waiting: Arc<Mutex<Option<String>>> = Arc::default();
    let seen = waiting.clone();
    let online = Online::new(data, move |url| {
        *seen.lock().unwrap() = Some(url.clone());
        emit(Event::SignIn(url));
    });
    refresh(&online).await;
    (online, waiting)
}

async fn refresh(online: &Online) {
    online.account.refresh_config().await;
    online.account.refresh_status().await;
}

/// Signs in, taking `stop` or the pasted address meanwhile. False when stopped.
async fn sign_in(online: &Online, waiting: &Mutex<Option<String>>, input: &mut tokio::sync::mpsc::UnboundedReceiver<String>) -> bool {
    emit(Event::Status("signing_in"));
    let account = online.account.clone();
    let flow = async {
        account.sign_in().await;
        refresh(online).await;
    };
    tokio::pin!(flow);
    loop {
        tokio::select! {
            () = &mut flow => return true,
            line = input.recv() => {
                let url = waiting.lock().unwrap().clone();
                match line.map_or(Command::Stop, |l| command(url.as_deref(), &l)) {
                    Command::Stop => {
                        online.account.cancel_sign_in();
                        emit(Event::Status("stopped"));
                        return false;
                    }
                    Command::Paste { port, path } => {
                        // The sign-in being waited for answers this, so it must keep being polled meanwhile.
                        tokio::task::spawn_blocking(move || {
                            if let Err(e) = online::deliver(port, &path) {
                                emit(Event::Error(e));
                            }
                        });
                    }
                    Command::Bad(e) => emit(Event::Error(e)),
                    // Nothing is shared yet, so there is no address to change.
                    Command::Claim(_) | Command::Release | Command::Nothing => {}
                }
            }
        }
    }
}

/// `voxelport-tui account …`: reports where the account stands, after doing what was asked.
pub async fn account(data: &Path, what: AccountCommand) -> Result<(), String> {
    let (online, waiting) = connect(data).await;
    match what {
        AccountCommand::Status => {}
        AccountCommand::SignIn => {
            if !online.gate().allowed && !sign_in(&online, &waiting, &mut input_lines()).await {
                return Ok(());
            }
        }
        AccountCommand::SignOut => {
            online.account.sign_out().await;
            refresh(&online).await;
        }
    }
    let snapshot = online.account.snapshot();
    emit(Event::Account { signed_in: snapshot.session, allowed: online.gate().allowed, name: snapshot.discord_name, id: short_id(&online.token), rank: snapshot.standing.map(|s| s.rank) });
    Ok(())
}

pub async fn run(data: &Path, options: Options) -> Result<(), String> {
    let mut input = input_lines();
    let (online, waiting) = connect(data).await;
    if !online.gate().allowed {
        if !sign_in(&online, &waiting, &mut input).await {
            return Ok(());
        }
        if !online.gate().allowed {
            return Err("Sign in with Discord and join the VoxelPort Discord server, then try again.".into());
        }
    }
    let (own, token) = identity(data, &options.server, options.primary)?;
    emit(Event::Status("connecting"));
    let route = online::route(options.region.clone(), load_address(&own).region).await;
    let host = route.host.clone();
    let mut public = Public::new(&own);
    public.open(route, token.clone(), options.ports);
    let mut recheck = tokio::time::interval(RECHECK);
    recheck.tick().await;
    let mut shown = None;
    loop {
        tokio::select! {
            event = public.event() => {
                match &event {
                    Some(TunnelEvent::Rank(rank)) => emit(Event::Rank(rank.clone())),
                    Some(TunnelEvent::VoiceAssigned(port)) => emit(Event::Voice(port.map(|p| (host.clone(), p)))),
                    Some(TunnelEvent::VoiceError(e) | TunnelEvent::NameError(e)) => emit(Event::Error(e.clone())),
                    Some(TunnelEvent::Name { name, address }) => emit(Event::Name { name: name.clone(), address: address.clone() }),
                    // Geyser reads this at its next start.
                    Some(TunnelEvent::Assigned { bedrock_port: Some(port), .. }) if options.ports.separate_bedrock => {
                        if let Err(e) = remember_bedrock_endpoint(&own, &options.server, &token, &Endpoint { public_host: host.clone(), public_port: *port }) {
                            emit(Event::Error(e));
                        }
                    }
                    _ => {}
                }
                // Reported above in its own form.
                let said = matches!(event, Some(TunnelEvent::NameError(_) | TunnelEvent::VoiceError(_)));
                match public.handle(event).filter(|_| !said) {
                    Some(Signal::Say(m)) => emit(Event::Log(m)),
                    Some(Signal::Problem(m)) => emit(Event::Error(m)),
                    Some(Signal::Closed) => break,
                    _ => {}
                }
                let now = public.address().map(|a| (a, public.bedrock_port));
                if now != shown {
                    shown = now.clone();
                    if let Some((address, bedrock)) = now {
                        emit(Event::Online { address, bedrock: bedrock.map(|p| (host.clone(), p)) });
                    }
                }
            }
            line = input.recv() => {
                match line.map_or(Command::Stop, |l| command(None, &l)) {
                    Command::Stop => break,
                    // The relay decides who may have an address; its answer arrives as an event.
                    Command::Claim(name) => if let Err(e) = public.claim(&name) { emit(Event::Error(e)); },
                    Command::Release => if let Err(e) = public.release() { emit(Event::Error(e)); },
                    Command::Bad(e) => emit(Event::Error(e)),
                    Command::Paste { .. } | Command::Nothing => {}
                }
            }
            _ = recheck.tick() => {
                refresh(&online).await;
                if !online.gate().allowed {
                    emit(Event::Error("Sharing stopped: the Discord membership could not be confirmed.".into()));
                    break;
                }
            }
        }
    }
    public.close();
    // Give the tunnel a moment to say goodbye to the relay.
    tokio::time::sleep(Duration::from_millis(300)).await;
    emit(Event::Status("stopped"));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(s: &str) -> Result<Options, String> {
        Options::parse(&s.split_whitespace().collect::<Vec<_>>())
    }

    #[test]
    fn a_java_server_needs_a_name_and_a_port() {
        let o = parse("--server 1b4e28ba-2fa1 --port 25565").unwrap();
        assert_eq!((o.server.as_str(), o.ports.java, o.ports.udp), ("1b4e28ba-2fa1", 25565, None));
        for bad in ["", "--port 25565", "--server a", "--server a --port 0", "--server a --port 70000", "--server a --port 25565 --what"] {
            assert!(parse(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn the_server_name_cannot_leave_the_data_folder() {
        for bad in ["..", "a/b", "a\\b", "C:", &"x".repeat(65)] {
            assert!(Options::parse(&["--server", bad, "--port", "25565"]).is_err(), "{bad}");
        }
    }

    #[test]
    fn geyser_gets_its_own_bedrock_port_and_a_bedrock_server_shares_the_main_one() {
        let geyser = parse("--server a --port 25565 --bedrock-port 19132").unwrap().ports;
        assert_eq!((geyser.udp, geyser.separate_bedrock), (Some(19132), true));
        let bds = parse("--server a --port 19132 --bedrock-server").unwrap().ports;
        assert_eq!((bds.udp, bds.separate_bedrock), (Some(19132), false));
    }

    #[test]
    fn stop_and_a_pasted_sign_in_address_are_understood() {
        let start = Some("https://accounts.example/app?port=44709");
        assert_eq!(command(start, "stop"), Command::Stop);
        assert_eq!(command(start, "  "), Command::Nothing);
        assert_eq!(command(start, "http://127.0.0.1:44709/?code=Ab-c"), Command::Paste { port: 44709, path: "/?code=Ab-c".into() });
        assert!(matches!(command(start, "http://127.0.0.1:1/?code=x"), Command::Bad(_)), "an older link");
        assert!(matches!(command(None, "http://127.0.0.1:44709/?code=x"), Command::Bad(_)), "no sign-in is waiting");
    }

    #[test]
    fn the_account_can_be_asked_about_signed_in_and_out() {
        assert_eq!(AccountCommand::parse(&["status"]).unwrap(), AccountCommand::Status);
        assert_eq!(AccountCommand::parse(&["sign-in"]).unwrap(), AccountCommand::SignIn);
        assert_eq!(AccountCommand::parse(&["sign-out"]).unwrap(), AccountCommand::SignOut);
        for bad in [&[][..], &["delete"][..], &["status", "now"][..]] {
            assert!(AccountCommand::parse(bad).is_err(), "{bad:?}");
        }
        assert_eq!(Event::Account { signed_in: true, allowed: true, name: Some("Traz".into()), id: "0123456789ab".into(), rank: Some("supporter".into()) }.line(), r#"{"event":"account","signed_in":true,"allowed":true,"name":"Traz","id":"0123456789ab","rank":"supporter"}"#);
        assert_eq!(Event::Account { signed_in: false, allowed: false, name: None, id: "0123456789ab".into(), rank: None }.line(), r#"{"event":"account","signed_in":false,"allowed":false,"name":null,"id":"0123456789ab","rank":null}"#);
    }

    #[test]
    fn a_region_can_be_chosen_and_is_automatic_otherwise() {
        assert_eq!(parse("--server a --port 25565").unwrap().region, "auto");
        for id in ["auto", "in", "eu", "la"] {
            assert_eq!(parse(&format!("--server a --port 25565 --region {id}")).unwrap().region, id);
        }
        assert!(parse("--server a --port 25565 --region mars").is_err());
        assert!(parse("--server a --port 25565 --region").is_err());
    }

    #[test]
    fn voice_chat_and_the_account_identity_are_opt_in() {
        let plain = parse("--server a --port 25565").unwrap();
        assert_eq!((plain.primary, plain.ports.voice), (false, None));
        let full = parse("--server a --port 25565 --primary --voice-port 24454").unwrap();
        assert_eq!((full.primary, full.ports.voice), (true, Some(24454)));
        assert!(parse("--server a --port 25565 --voice-port 0").is_err());
    }

    #[test]
    fn an_address_can_be_claimed_and_released_while_sharing() {
        assert_eq!(command(None, "claim Traz"), Command::Claim("traz".into()));
        assert_eq!(command(None, "release"), Command::Release);
        for bad in ["claim", "claim a b", "claim -x", "claim x.y"] {
            assert!(matches!(command(None, bad), Command::Bad(_)), "{bad}");
        }
    }

    #[test]
    fn perks_are_reported_as_they_arrive() {
        assert_eq!(Event::Rank(Some("supporter_plus".into())).line(), r#"{"event":"rank","rank":"supporter_plus"}"#);
        assert_eq!(Event::Voice(Some(("play.voxelport.in".into(), 26003))).line(), r#"{"event":"voice","voice":{"host":"play.voxelport.in","port":26003}}"#);
        assert_eq!(Event::Voice(None).line(), r#"{"event":"voice","voice":null}"#);
        assert_eq!(Event::Name { name: "traz".into(), address: "traz.voxelport.in".into() }.line(), r#"{"event":"name","name":"traz","address":"traz.voxelport.in"}"#);
        assert_eq!(Event::LaunchArgs(vec!["-Da=1".into()]).line(), r#"{"event":"launch_args","args":["-Da=1"]}"#);
    }

    #[test]
    fn geyser_is_told_the_public_address_once_it_is_known() {
        let data = tempfile::tempdir().unwrap();
        let first = launch_args(data.path(), "alpha", false, 19132).unwrap();
        assert!(first.contains(&"-DgeyserUdpPort=19132".to_string()), "{first:?}");
        assert!(!first.iter().any(|a| a.contains("Advertise")), "nothing is known yet");

        let (own, token) = identity(data.path(), "alpha", false).unwrap();
        remember_bedrock_endpoint(&own, "alpha", &token, &Endpoint { public_host: "play.voxelport.in".into(), public_port: 26002 }).unwrap();

        let later = launch_args(data.path(), "alpha", false, 19132).unwrap();
        assert!(later.contains(&"-DgeyserAdvertiseAddresses=play.voxelport.in:26002".to_string()), "{later:?}");
    }

    #[test]
    fn every_run_starts_by_saying_hello() {
        assert_eq!(Event::Hello.line(), r#"{"event":"hello","protocol":1,"version":"2.0.0"}"#);
    }

    #[test]
    fn any_game_can_be_forwarded_over_tcp_udp_or_both() {
        let ports = |p: &str| parse(&format!("--server a --port 7777 --protocol {p}")).unwrap().ports;
        assert_eq!((ports("tcp").java, ports("tcp").udp), (7777, None));
        assert_eq!((ports("udp").java, ports("udp").udp, ports("udp").separate_bedrock), (0, Some(7777), false), "nothing over TCP");
        assert_eq!((ports("both").java, ports("both").udp, ports("both").separate_bedrock), (7777, Some(7777), false));
        for bad in ["--protocol sctp", "--protocol tcp --bedrock-server", "--protocol tcp --bedrock-port 19132"] {
            assert!(parse(&format!("--server a --port 7777 {bad}")).is_err(), "{bad}");
        }
    }

    #[test]
    fn what_it_reports_is_one_json_object_per_line() {
        let line = Event::Online { address: "play.voxelport.in:26001".into(), bedrock: Some(("play.voxelport.in".into(), 26002)) }.line();
        assert_eq!(line, r#"{"event":"online","address":"play.voxelport.in:26001","bedrock":{"host":"play.voxelport.in","port":26002}}"#);
        assert_eq!(Event::Online { address: "a:1".into(), bedrock: None }.line(), r#"{"event":"online","address":"a:1","bedrock":null}"#);
        assert_eq!(Event::SignIn("https://x".into()).line(), r#"{"event":"sign_in","url":"https://x"}"#);
        assert_eq!(Event::Error("a\nb".into()).line(), r#"{"event":"error","message":"a\nb"}"#);
        assert_eq!(Event::Status("connecting").line(), r#"{"event":"status","state":"connecting"}"#);
    }
}
