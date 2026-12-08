use super::{Result, VerifiedEntry};
use std::{path::Path, process::Command};

fn cli_name(platform: &str) -> Result<&'static str> {
    match platform {
        "antigravity" => Ok("agy"),
        "claude" => Ok("claude"),
        _ => Err("launch"),
    }
}

pub(super) fn open(platform: &str, entry: &VerifiedEntry, directory: &Path) -> Result<()> {
    if entry.desktop {
        if !cfg!(target_os = "macos") {
            return Err("launch");
        }
        // program 是已核验 app 包内的 GUI 可执行文件。
        return Command::new(&entry.program)
            .args(&entry.args)
            .current_dir(directory)
            .spawn()
            .map(|_| ())
            .map_err(|_| "launch");
    }
    open_terminal(cli_name(platform)?, directory)
}

#[cfg(target_os = "linux")]
fn open_terminal(client: &str, directory: &Path) -> Result<()> {
    // 终端可能由已有进程创建，在终端内切换目录，路径始终作为独立参数传入。
    for (terminal, execute) in [
        ("x-terminal-emulator", "-e"),
        ("gnome-terminal", "--"),
        ("xterm", "-e"),
    ] {
        match Command::new(terminal)
            .args([execute, "/bin/sh", "-c", LINUX_LAUNCH, "launch"])
            .arg(directory)
            .arg(client)
            .spawn()
        {
            Ok(_) => return Ok(()),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
            Err(_) => return Err("launch"),
        }
    }
    Err("launch")
}

#[cfg(target_os = "linux")]
const LINUX_LAUNCH: &str = r#"cd "$1" && exec "${SHELL:-/bin/sh}" -ic "$2""#;

#[cfg(any(test, target_os = "macos"))]
fn terminal_script(client: &str, directory: &Path) -> Result<String> {
    let directory = directory.to_str().ok_or("launch")?.replace('\'', "'\\''");
    Ok(format!(
        "#!/bin/sh\nset -e\n/bin/rm -f \"$0\"\ncd '{directory}'\nexec \"${{SHELL:-/bin/zsh}}\" -lic {client}\n"
    ))
}

#[cfg(target_os = "macos")]
fn open_terminal(client: &str, directory: &Path) -> Result<()> {
    use std::{io::Write, os::unix::fs::PermissionsExt};
    let mut file = tempfile::Builder::new()
        .suffix(".command")
        .tempfile()
        .map_err(|_| "launch")?;
    file.write_all(terminal_script(client, directory)?.as_bytes())
        .map_err(|_| "launch")?;
    file.as_file()
        .set_permissions(std::fs::Permissions::from_mode(0o700))
        .map_err(|_| "launch")?;
    let path = file.into_temp_path().keep().map_err(|_| "launch")?;
    match Command::new("/usr/bin/open")
        .args(["-a", "Terminal"])
        .arg(&path)
        .status()
    {
        Ok(status) if status.success() => Ok(()),
        _ => {
            let _ = std::fs::remove_file(path);
            Err("launch")
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cli_uses_only_known_terminal_commands() {
        assert_eq!(cli_name("antigravity"), Ok("agy"));
        assert_eq!(cli_name("claude"), Ok("claude"));
        assert_eq!(cli_name("claude; exit"), Err("launch"));
    }

    #[test]
    fn terminal_preserves_directory_and_passes_only_the_command() {
        use std::os::unix::fs::PermissionsExt;
        let root = tempfile::tempdir().unwrap();
        let directory = root.path().join("a ' $(exit 1)\n b");
        std::fs::create_dir(&directory).unwrap();
        let shell = root.path().join("user shell");
        std::fs::write(&shell, "#!/bin/sh\nprintf '%s\\n' \"$@\" > received\n").unwrap();
        std::fs::set_permissions(&shell, std::fs::Permissions::from_mode(0o700)).unwrap();
        let script = root.path().join("launch.command");
        std::fs::write(&script, terminal_script("agy", &directory).unwrap()).unwrap();
        assert!(
            Command::new("/bin/sh")
                .arg(&script)
                .env("SHELL", &shell)
                .status()
                .unwrap()
                .success()
        );
        assert!(!script.exists());
        let received = directory.join("received");
        assert_eq!(std::fs::read_to_string(&received).unwrap(), "-lic\nagy\n");
        #[cfg(target_os = "linux")]
        {
            assert!(
                Command::new("/bin/sh")
                    .args(["-c", LINUX_LAUNCH, "launch"])
                    .arg(&directory)
                    .arg("claude")
                    .env("SHELL", &shell)
                    .status()
                    .unwrap()
                    .success()
            );
            assert_eq!(std::fs::read_to_string(received).unwrap(), "-ic\nclaude\n");
        }
    }
}
