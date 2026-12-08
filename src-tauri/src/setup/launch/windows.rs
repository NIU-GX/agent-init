use super::{Result, VerifiedEntry};
use std::{
    ffi::{OsStr, OsString},
    os::windows::{
        ffi::{OsStrExt, OsStringExt},
        io::{AsRawHandle, FromRawHandle, OwnedHandle},
    },
    path::{Path, PathBuf},
    ptr::{null, null_mut},
};

use windows_sys::Win32::{
    Security::{TOKEN_DUPLICATE, TOKEN_QUERY},
    System::{
        Environment::{CreateEnvironmentBlock, DestroyEnvironmentBlock},
        SystemInformation::GetSystemWindowsDirectoryW,
        Threading::{
            CREATE_NEW_CONSOLE, CREATE_UNICODE_ENVIRONMENT, CreateProcessW, GetCurrentProcess,
            OpenProcessToken, PROCESS_INFORMATION, STARTUPINFOW,
        },
    },
};

fn windows_directory() -> Result<PathBuf> {
    let mut buf = [0u16; 260];
    let len = unsafe { GetSystemWindowsDirectoryW(buf.as_mut_ptr(), buf.len() as u32) } as usize;
    if len == 0 || len >= buf.len() {
        return Err("launch");
    }
    Ok(OsString::from_wide(&buf[..len]).into())
}

fn wide(value: &OsStr) -> Result<Vec<u16>> {
    let mut value: Vec<_> = value.encode_wide().collect();
    if value.contains(&0) {
        return Err("launch");
    }
    value.push(0);
    Ok(value)
}

fn start(program: &Path, arguments: &OsStr, directory: &Path, flags: u32) -> Result<()> {
    let mut command = OsString::from("\"");
    command.push(program);
    command.push("\" ");
    command.push(arguments);
    let mut command = wide(&command)?;
    let program = wide(program.as_os_str())?;
    let directory = wide(directory.as_os_str())?;
    // 使用系统分配的新控制台输入输出，即使父进程重定向了标准句柄。
    let startup = STARTUPINFOW {
        cb: size_of::<STARTUPINFOW>() as u32,
        ..Default::default()
    };
    let mut process = PROCESS_INFORMATION::default();
    let mut token = null_mut();
    unsafe {
        if OpenProcessToken(
            GetCurrentProcess(),
            TOKEN_QUERY | TOKEN_DUPLICATE,
            &mut token,
        ) == 0
        {
            return Err("launch");
        }
        let token = OwnedHandle::from_raw_handle(token);
        let mut block = null_mut();
        if CreateEnvironmentBlock(&mut block, token.as_raw_handle(), 0) == 0 {
            return Err("launch");
        }
        let ok = CreateProcessW(
            program.as_ptr(),
            command.as_mut_ptr(),
            null(),
            null(),
            0,
            flags | CREATE_UNICODE_ENVIRONMENT,
            block,
            directory.as_ptr(),
            &startup,
            &mut process,
        );
        DestroyEnvironmentBlock(block);
        if ok == 0 {
            return Err("launch");
        }
        drop(OwnedHandle::from_raw_handle(process.hThread));
        drop(OwnedHandle::from_raw_handle(process.hProcess));
    }
    Ok(())
}

// PowerShell 单引号字符串也接受弯引号作边界。Win32 文件名中不能有双引号。
fn path_literal(path: &Path) -> Result<String> {
    let text = path.to_str().ok_or("launch")?;
    if text.contains('"') {
        return Err("launch");
    }
    let mut result = String::from("'");
    for c in text.chars() {
        if matches!(c, '\'' | '\u{2018}' | '\u{2019}' | '\u{201a}' | '\u{201b}') {
            result.push('\'');
        }
        result.push(c);
    }
    result.push('\'');
    Ok(result)
}

fn terminal_script(client: &str, directory: &Path) -> Result<String> {
    let directory = path_literal(directory)?;
    // 在系统目录解析一次命令，再进入项目。外部命令始终以已解析的入口执行。
    Ok(format!(
        "$ErrorActionPreference='Stop'; \
         Set-Location -LiteralPath $PSHOME; \
         $client=Get-Command -Name {client}; \
         if ($client -is [System.Management.Automation.AliasInfo]) {{ $client=$client.ResolvedCommand }}; \
         Set-Location -LiteralPath {directory}; & $client"
    ))
}

pub(super) fn open(platform: &str, entry: &VerifiedEntry, directory: &Path) -> Result<()> {
    let windows = windows_directory()?;
    match (platform, entry.desktop) {
        ("codex", true) => start(
            &windows.join("explorer.exe"),
            OsStr::new(r"shell:AppsFolder\OpenAI.Codex_2p2nqsd0c76g0!App"),
            &windows,
            0,
        ),
        ("claude", false) if let Some(script) = &entry.script => {
            entry.validate()?;
            let mut arg = OsString::from("\"");
            arg.push(script);
            arg.push("\"");
            start(&entry.program, &arg, directory, CREATE_NEW_CONSOLE)
        }
        ("antigravity" | "claude", false) => {
            let client = if platform == "antigravity" {
                "agy"
            } else {
                "claude"
            };
            let shell = windows.join(r"System32\WindowsPowerShell\v1.0\powershell.exe");
            let script = terminal_script(client, directory)?;
            start(
                &shell,
                format!(r#"-NoLogo -Command "{script}""#).as_ref(),
                &windows,
                CREATE_NEW_CONSOLE,
            )
        }
        _ => Err("launch"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs, os::windows::process::CommandExt, process::Command};

    #[test]
    fn terminal_fixture_receives_project_directory_and_no_model_arguments() {
        let root = tempfile::tempdir().unwrap();
        let project = root.path().join("工程 '[demo] ’ & $dir");
        let bin = root.path().join("bin");
        fs::create_dir(&project).unwrap();
        fs::create_dir(&bin).unwrap();
        for client in ["agy", "claude"] {
            fs::write(
                bin.join(format!("{client}.cmd")),
                "@echo off\r\n>received echo fixture[%*]\r\n",
            )
            .unwrap();
            fs::write(project.join(format!("{client}.exe")), b"decoy").unwrap();
            run_fixture(client, &project, &bin, "");
            let receipt = project.join("received");
            assert_eq!(fs::read_to_string(&receipt).unwrap().trim(), "fixture[]");
            fs::remove_file(receipt).unwrap();
        }
    }

    fn run_fixture(client: &str, project: &Path, bin: &Path, profile: &str) {
        let windows = windows_directory().unwrap();
        let shell = windows.join(r"System32\WindowsPowerShell\v1.0\powershell.exe");
        let script = terminal_script(client, project).unwrap();
        let output = Command::new(shell)
            .arg("-NoProfile")
            .raw_arg(format!(r#"-Command "{profile} {script}""#))
            .current_dir(&windows)
            .env("Path", bin)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
    }

    #[test]
    fn terminal_uses_profile_function_and_alias_before_path_entry() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(
            dir.path().join("agy.cmd"),
            "@echo off\r\n>received echo executable\r\n",
        )
        .unwrap();
        for (profile, expected) in [
            "function agy { Set-Content -LiteralPath received -Value function -Encoding ascii };",
            "function fixture { Set-Content -LiteralPath received -Value alias -Encoding ascii }; Set-Alias agy fixture;",
            "",
        ].into_iter().zip(["function", "alias", "executable"]) {
            run_fixture("agy", dir.path(), dir.path(), profile);
            let receipt = dir.path().join("received");
            assert_eq!(fs::read_to_string(&receipt).unwrap().trim(), expected);
            fs::remove_file(receipt).unwrap();
        }
    }
}
