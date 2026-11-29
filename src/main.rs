//! VoxelPort agent: shares a server that another program runs. It manages no servers.

mod callback;
mod online;
mod public;
mod share;

use std::path::PathBuf;
use std::process::ExitCode;

const USAGE: &str = "usage: voxelport-agent version
       voxelport-agent --data <folder> tunnel --server <name> --port <number> [--bedrock-port <number> | --bedrock-server]
                                              [--region auto|in|eu|la] [--voice-port <number>] [--primary] [--protocol tcp|udp|both]
       voxelport-agent --data <folder> launch-args --server <name> --port <number> --bedrock-port <number> [--primary]
       voxelport-agent --data <folder> account status | sign-in | sign-out";

fn run(args: &[&str]) -> Result<(), String> {
    let ["--data", data, command @ ..] = args else { return Err(USAGE.to_string()) };
    let data = PathBuf::from(data);
    std::fs::create_dir_all(&data).map_err(|e| format!("Cannot use {}: {e}", data.display()))?;
    let runtime = || tokio::runtime::Runtime::new().map_err(|e| e.to_string());
    match command {
        ["tunnel", rest @ ..] => {
            let options = share::Options::parse(rest)?;
            runtime()?.block_on(share::run(&data, options))
        }
        ["account", rest @ ..] => {
            let what = share::AccountCommand::parse(rest)?;
            runtime()?.block_on(share::account(&data, what))
        }
        ["launch-args", rest @ ..] => share::print_launch_args(&data, rest),
        _ => Err(USAGE.to_string()),
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    // Every run says hello first, so a host app knows what it is talking to.
    share::emit(share::Event::Hello);
    if args == ["version"] || args == ["--version"] {
        return ExitCode::SUCCESS;
    }
    match run(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            share::emit(share::Event::Error(message));
            ExitCode::FAILURE
        }
    }
}
