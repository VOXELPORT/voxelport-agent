//! VoxelPort agent. Run on its own, it links to a VoxelPort account and keeps the tunnels made on the website
//! running. Host apps such as PocketMC drive it with the `--data` commands instead. It manages no servers.

mod autostart;
mod callback;
mod cloud;
mod online;
mod public;
mod runner;
mod share;

use std::path::{Path, PathBuf};
use std::process::ExitCode;

const USAGE: &str = "usage: voxelport-agent [run]                 link if needed, then run the tunnels made on web.voxelport.in
       voxelport-agent install | uninstall    start with the computer, or stop doing that
       voxelport-agent status | unlink        whether this computer is linked, or forget the link
       voxelport-agent version
       add --data <folder> to any of these to keep the agent's files somewhere else

for host apps:
       voxelport-agent --data <folder> tunnel --server <name> --port <number> [--bedrock-port <number> | --bedrock-server]
                                              [--region auto|in|eu|la] [--voice-port <number>] [--primary] [--protocol tcp|udp|both]
       voxelport-agent --data <folder> launch-args --server <name> --port <number> --bedrock-port <number> [--primary]
       voxelport-agent --data <folder> account status | sign-in | sign-out";

fn default_data() -> Option<PathBuf> {
    let var = |k: &str| std::env::var_os(k).filter(|v| !v.is_empty()).map(PathBuf::from);
    let base = if cfg!(windows) { var("APPDATA") } else { var("XDG_DATA_HOME").or_else(|| var("HOME").map(|h| h.join(".local/share"))) };
    base.map(|b| b.join("voxelport-agent"))
}

fn runtime() -> Result<tokio::runtime::Runtime, String> {
    tokio::runtime::Runtime::new().map_err(|e| e.to_string())
}

fn prepare(data: &Path) -> Result<(), String> {
    std::fs::create_dir_all(data).map_err(|e| format!("Cannot use {}: {e}", data.display()))
}

/// The commands a person types.
fn own(command: &str, data: &Path) -> Result<(), String> {
    prepare(data)?;
    let link = || {
        cloud::Cloud::link(data, |code, url| {
            println!("To link this computer, open:\n\n    {url}\n\nand check the code is {code}. Waiting...");
            voxelport_core::secrets::open_url(url);
        })
    };
    match command {
        "run" => {
            let cloud = match cloud::Cloud::load(data) {
                Some(cloud) => cloud,
                None => {
                    let cloud = link()?;
                    println!("Linked.");
                    cloud
                }
            };
            let ended = runtime()?.block_on(runner::run(data, cloud));
            if ended.is_err() {
                // Removed on the website: forget the key, so the next run links again.
                let _ = cloud::Cloud::forget(data);
            }
            ended
        }
        "install" => {
            if cloud::Cloud::load(data).is_none() {
                link()?;
            }
            autostart::install(data).map(|m| println!("{m}"))
        }
        "uninstall" => autostart::uninstall().map(|m| println!("{m}")),
        "status" => {
            println!("{}", if cloud::Cloud::load(data).is_some() { "Linked." } else { "Not linked." });
            Ok(())
        }
        "unlink" => {
            cloud::Cloud::forget(data).map_err(|e| e.to_string())?;
            println!("Forgotten here. Also remove the agent on web.voxelport.in.");
            Ok(())
        }
        _ => Err(USAGE.to_string()),
    }
}

/// The commands a host app sends: everything said is one line of JSON.
fn hosted(data: &Path, command: &[&str]) -> Result<(), String> {
    prepare(data)?;
    match command {
        ["tunnel", rest @ ..] => {
            let options = share::Options::parse(rest)?;
            runtime()?.block_on(share::run(data, options))
        }
        ["account", rest @ ..] => {
            let what = share::AccountCommand::parse(rest)?;
            runtime()?.block_on(share::account(data, what))
        }
        ["launch-args", rest @ ..] => share::print_launch_args(data, rest),
        _ => Err(USAGE.to_string()),
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut args: Vec<&str> = args.iter().map(String::as_str).collect();
    if args == ["version"] || args == ["--version"] {
        share::emit(share::Event::Hello);
        return ExitCode::SUCCESS;
    }
    if args == ["help"] || args == ["--help"] || args == ["-h"] {
        println!("{USAGE}");
        return ExitCode::SUCCESS;
    }
    // Host apps always start with --data <folder> followed by their command.
    if let ["--data", data, command @ ("tunnel" | "account" | "launch-args"), rest @ ..] = args.as_slice() {
        share::emit(share::Event::Hello);
        return match hosted(Path::new(data), &[&[*command], rest].concat()) {
            Ok(()) => ExitCode::SUCCESS,
            Err(message) => {
                share::emit(share::Event::Error(message));
                ExitCode::FAILURE
            }
        };
    }
    let mut data = None;
    if let Some(at) = args.iter().position(|a| *a == "--data") {
        if at + 1 < args.len() {
            data = Some(PathBuf::from(args.remove(at + 1)));
            args.remove(at);
        }
    }
    let result = match (data.or_else(default_data), args.as_slice()) {
        (Some(data), []) => own("run", &data),
        (Some(data), [command]) => own(command, &data),
        (None, _) => Err("No home folder found. Use --data <folder>.".to_string()),
        _ => Err(USAGE.to_string()),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("{message}");
            ExitCode::FAILURE
        }
    }
}
