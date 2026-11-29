//! `install` / `uninstall`: start the agent with the computer. Windows: a task that runs when you sign in (no
//! administrator needed). Linux: a systemd user service.

use std::path::Path;
use std::process::Command;

const NAME: &str = "VoxelPort Agent";

/// The unit file for Linux.
pub fn unit(program: &Path, data: &Path) -> String {
    format!(
        "[Unit]\nDescription=VoxelPort agent\nAfter=network-online.target\n\n[Service]\nExecStart=\"{}\" run --data \"{}\"\nRestart=on-failure\nRestartSec=10\n\n[Install]\nWantedBy=default.target\n",
        program.display(),
        data.display()
    )
}

/// What Windows runs at sign-in. Quoted, because both paths may have spaces.
pub fn task_command(program: &Path, data: &Path) -> String {
    format!("\"{}\" run --data \"{}\"", program.display(), data.display())
}

fn ran(command: &mut Command) -> Result<(), String> {
    let status = command.status().map_err(|e| e.to_string())?;
    status.success().then_some(()).ok_or_else(|| format!("{:?} failed", command.get_program()))
}

pub fn install(data: &Path) -> Result<String, String> {
    let program = std::env::current_exe().map_err(|e| e.to_string())?;
    if cfg!(windows) {
        ran(Command::new("schtasks").args(["/Create", "/F", "/SC", "ONLOGON", "/RL", "LIMITED", "/TN", NAME, "/TR"]).arg(task_command(&program, data)))?;
        ran(Command::new("schtasks").args(["/Run", "/TN", NAME]))?;
        Ok("The agent now starts when you sign in to Windows, and has been started.".into())
    } else {
        let config = std::env::var_os("XDG_CONFIG_HOME").map(std::path::PathBuf::from).or_else(|| std::env::var_os("HOME").map(|h| Path::new(&h).join(".config"))).ok_or("No home folder found.")?;
        let folder = config.join("systemd/user");
        std::fs::create_dir_all(&folder).map_err(|e| e.to_string())?;
        std::fs::write(folder.join("voxelport-agent.service"), unit(&program, data)).map_err(|e| e.to_string())?;
        ran(Command::new("systemctl").args(["--user", "daemon-reload"]))?;
        ran(Command::new("systemctl").args(["--user", "enable", "--now", "voxelport-agent.service"]))?;
        Ok("The agent runs as a systemd user service. To keep it running while you are signed out: loginctl enable-linger".into())
    }
}

pub fn uninstall() -> Result<String, String> {
    if cfg!(windows) {
        let _ = Command::new("schtasks").args(["/End", "/TN", NAME]).status();
        ran(Command::new("schtasks").args(["/Delete", "/F", "/TN", NAME]))?;
    } else {
        ran(Command::new("systemctl").args(["--user", "disable", "--now", "voxelport-agent.service"]))?;
    }
    Ok("The agent no longer starts by itself.".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_with_spaces_stay_whole() {
        let (program, data) = (Path::new("/opt/Voxel Port/voxelport-agent"), Path::new("/home/a b/.vp"));
        assert!(unit(program, data).contains("ExecStart=\"/opt/Voxel Port/voxelport-agent\" run --data \"/home/a b/.vp\""));
        assert_eq!(task_command(program, data), "\"/opt/Voxel Port/voxelport-agent\" run --data \"/home/a b/.vp\"");
    }
}
