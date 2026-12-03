use super::Result;
use std::path::Path;

fn same_entry(left: &str, right: &str) -> bool {
    let clean = |s: &str| {
        s.trim()
            .trim_matches('"')
            .trim_end_matches(['/', '\\'])
            .replace('/', "\\")
    };
    if cfg!(windows) {
        clean(left).eq_ignore_ascii_case(&clean(right))
    } else {
        left.trim().trim_end_matches('/') == right.trim_end_matches('/')
    }
}
fn add_entry(original: &str, directory: &str, separator: char) -> String {
    if original.split(separator).any(|v| same_entry(v, directory)) {
        original.into()
    } else if original.is_empty() {
        directory.into()
    } else {
        format!("{directory}{separator}{original}")
    }
}

#[cfg(windows)]
pub fn ready(binary: &Path) -> Result<bool> {
    use winreg::{RegKey, enums::*};
    let key = RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey("Environment")
        .map_err(|_| "无法读取当前用户环境变量")?;
    let path: String = match key.get_value("Path") {
        Ok(path) => path,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(_) => return Err("无法读取当前用户 PATH".into()),
    };
    let directory = binary.parent().ok_or("工具路径无效")?.to_string_lossy();
    Ok(path.split(';').any(|v| same_entry(v, &directory)))
}

#[cfg(windows)]
pub fn register(binary: &Path) -> Result<()> {
    use std::os::windows::ffi::OsStrExt;
    use winreg::{RegKey, RegValue, enums::*};
    let directory = binary.parent().ok_or("工具路径无效")?.to_string_lossy();
    let key = RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey_with_flags("Environment", KEY_READ | KEY_WRITE)
        .map_err(|_| "无法配置终端入口，请重试完成安装")?;
    let old = match key.get_raw_value("Path") {
        Ok(value) if matches!(value.vtype, REG_SZ | REG_EXPAND_SZ) => Some(value),
        Ok(_) => return Err("当前用户 PATH 类型异常，未作修改".into()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
        Err(_) => return Err("无法读取当前用户 PATH，未作修改".into()),
    };
    let original: String = match &old {
        Some(_) => key.get_value("Path").map_err(|_| "无法解析当前用户 PATH")?,
        None => String::new(),
    };
    let updated = add_entry(&original, &directory, ';');
    if updated != original {
        // 保留原值类型和所有既有条目，不使用会展开变量或截断 PATH 的 setx。
        let bytes = std::ffi::OsStr::new(&updated)
            .encode_wide()
            .chain(Some(0))
            .flat_map(u16::to_le_bytes)
            .collect();
        key.set_raw_value(
            "Path",
            &RegValue {
                bytes,
                vtype: old
                    .as_ref()
                    .map(|v| v.vtype.clone())
                    .unwrap_or(REG_EXPAND_SZ),
            },
        )
        .map_err(|_| "工具已安装，但终端入口配置失败，请重试完成安装")?;
    }
    if !ready(binary)? {
        return Err("终端入口写入后验证失败，请重试完成安装".into());
    }
    let environment: Vec<u16> = "Environment\0".encode_utf16().collect();
    // 通知 Explorer 等启动器刷新环境；已打开的终端仍需完全退出后重新打开。
    unsafe {
        use windows_sys::Win32::UI::WindowsAndMessaging::*;
        SendMessageTimeoutW(
            HWND_BROADCAST,
            WM_SETTINGCHANGE,
            0,
            environment.as_ptr() as isize,
            SMTO_ABORTIFHUNG,
            3000,
            std::ptr::null_mut(),
        );
    }
    Ok(())
}

#[cfg(not(windows))]
fn profile() -> Result<std::path::PathBuf> {
    let home = std::env::var_os("HOME").ok_or("找不到用户主目录")?;
    let home = std::path::PathBuf::from(home);
    let shell = std::env::var("SHELL").unwrap_or_default();
    if shell.ends_with("/zsh") {
        Ok(home.join(".zshenv"))
    } else if shell.ends_with("/bash") {
        if cfg!(target_os = "macos") {
            Ok(home.join(".bash_profile"))
        } else {
            Ok(home.join(".bashrc"))
        }
    } else if shell.ends_with("/fish") {
        Ok(home.join(".config/fish/conf.d/token-matrix-tools.fish"))
    } else {
        Err("当前终端类型暂不支持自动配置入口".into())
    }
}
#[cfg(not(windows))]
fn line(binary: &Path, fish: bool) -> Result<String> {
    let directory = binary
        .parent()
        .ok_or("工具路径无效")?
        .to_str()
        .ok_or("工具路径编码不支持")?;
    if directory.contains(['\n', '\r']) {
        return Err("工具路径包含不支持的字符".into());
    }
    if fish {
        Ok(format!(
            "fish_add_path -- '{}'",
            directory.replace('\\', "\\\\").replace('\'', "\\'")
        ))
    } else {
        Ok(format!(
            "export PATH='{}':\"$PATH\"",
            directory.replace('\'', "'\\''")
        ))
    }
}
#[cfg(not(windows))]
pub fn ready(binary: &Path) -> Result<bool> {
    let directory = binary.parent().ok_or("工具路径无效")?;
    if std::env::var_os("PATH").is_some_and(|p| std::env::split_paths(&p).any(|p| p == directory)) {
        return Ok(true);
    }
    let path = profile()?;
    let content = match std::fs::read_to_string(&path) {
        Ok(content) => content,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(false),
        Err(_) => return Err("无法读取终端配置".into()),
    };
    Ok(content.lines().any(|v| {
        v == line(binary, path.extension().is_some_and(|e| e == "fish")).unwrap_or_default()
    }))
}
#[cfg(not(windows))]
pub fn register(binary: &Path) -> Result<()> {
    use std::io::Write;
    if ready(binary)? {
        return Ok(());
    }
    let path = profile()?;
    if std::fs::symlink_metadata(&path).is_ok_and(|m| m.file_type().is_symlink()) {
        return Err("终端配置是链接文件，未自动修改".into());
    }
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|_| "无法创建终端配置目录")?;
    }
    let command = line(binary, path.extension().is_some_and(|e| e == "fish"))?;
    let mut file = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)
        .map_err(|_| "无法配置终端入口")?;
    writeln!(file, "\n# Token Matrix native tool entry\n{command}")
        .map_err(|_| "保存终端入口失败")?;
    file.sync_all().map_err(|_| "保存终端入口失败")?;
    if !ready(binary)? {
        return Err("终端入口验证失败".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn path_update_is_idempotent_and_preserves_existing_entries() {
        let original = "C:\\existing;%CUSTOM_NODE%;D:\\codex\\bin";
        let updated = add_entry(original, "C:\\app tools\\claude", ';');
        assert_eq!(updated, format!("C:\\app tools\\claude;{original}"));
        assert_eq!(add_entry(&updated, "C:\\app tools\\claude", ';'), updated);
        assert_eq!(add_entry("", "C:\\claude", ';'), "C:\\claude");
    }
}
