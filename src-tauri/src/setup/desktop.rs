use super::{
    Result,
    catalog::{DesktopIdentity, Target},
    discovery::{Client, Search, output},
};
use std::path::{Path, PathBuf};
use tokio::process::Command;

fn identity(target: &Target) -> Result<&DesktopIdentity> {
    target
        .lifecycle
        .as_ref()
        .and_then(|l| l.desktop.as_ref())
        .ok_or("desktopAdapterMissing")
}

fn powershell(script: String) -> Result<Command> {
    let system = std::env::var_os("SystemRoot").unwrap_or_else(|| "C:/Windows".into());
    let mut cmd =
        Command::new(PathBuf::from(system).join("System32/WindowsPowerShell/v1.0/powershell.exe"));
    cmd.args(["-NoProfile","-NonInteractive","-Command"]).arg(format!("$ErrorActionPreference='Stop'; [Console]::OutputEncoding=[Text.UTF8Encoding]::new($false); {script}"));
    Ok(cmd)
}
fn quote(value: &str) -> String {
    format!("'{}'", value.replace('\'', "''"))
}

#[async_trait::async_trait]
pub trait Host: Send + Sync {
    async fn run(&self, cmd: Command, seconds: u64) -> Result<(bool, String)>;
    async fn update(&self, cmd: Command) -> Result<()>;
    fn os(&self) -> &str;
}
pub struct System;
#[async_trait::async_trait]
impl Host for System {
    async fn run(&self, cmd: Command, seconds: u64) -> Result<(bool, String)> {
        output(cmd, seconds).await
    }
    async fn update(&self, cmd: Command) -> Result<()> {
        super::discovery::update(cmd).await
    }
    fn os(&self) -> &str {
        std::env::consts::OS
    }
}
fn host(_search: &Search) -> &dyn Host {
    #[cfg(test)]
    if let Some(host) = &_search.desktop_host {
        return host.as_ref();
    }
    &System
}
#[cfg(windows)]
pub async fn signed_version(binary: &Path, publisher: &str) -> Result<String> {
    certificate_version(&System, binary, publisher).await
}
async fn certificate_version(host: &dyn Host, binary: &Path, publisher: &str) -> Result<String> {
    let script = format!(
        "$p={}; $s=Get-AuthenticodeSignature -LiteralPath $p; if($s.Status -ne 'Valid' -or $s.SignerCertificate.GetNameInfo('SimpleName',$false) -ne {}){{exit 2}}; (Get-Item -LiteralPath $p).VersionInfo.ProductVersion",
        quote(binary.to_str().ok_or("unknownSource")?),
        quote(publisher)
    );
    let (ok, v) = host.run(powershell(script)?, 20).await?;
    if !ok {
        return Err("unknownSource");
    }
    Ok(v.trim().to_owned())
}

pub async fn find(search: &Search, target: &Target) -> Result<Option<Client>> {
    let id = identity(target)?;
    let host = host(search);
    match host.os() {
        "windows" => {
            if target
                .lifecycle
                .as_ref()
                .is_some_and(|p| p.channels.iter().any(|s| s == "msstore"))
            {
                let script = format!(
                    r#"$found=@(Get-AppxPackage | Where-Object PackageFamilyName -eq {} | Select-Object Publisher,InstallLocation,@{{N='Version';E={{$_.Version.ToString()}}}}); ConvertTo-Json -InputObject $found -Compress"#,
                    quote(&id.application)
                );
                let (ok, text) = host.run(powershell(script)?, 20).await?;
                if !ok {
                    return Err("discoveryFailed");
                }
                let rows: Vec<serde_json::Value> =
                    serde_json::from_str(&text).map_err(|_| "discoveryFailed")?;
                let Some(row) = rows.first() else {
                    return Ok(None);
                };
                if rows.len() != 1 || row["Publisher"] != id.publisher {
                    return Err("unknownSource");
                }
                let root = PathBuf::from(row["InstallLocation"].as_str().ok_or("unknownSource")?);
                let program = root.join(&id.executable);
                if !root.is_absolute() || !program.is_file() {
                    return Err("desktopAdapterMissing");
                }
                // MSIX 更新会更换版本目录，包族名在升级前后保持稳定。
                let raw = row["Version"].as_str().ok_or("discoveryFailed")?;
                let version = if raw.split('.').count() == 4 {
                    raw.strip_suffix(".0").unwrap_or(raw)
                } else {
                    raw
                };
                return Ok(Some(Client {
                    entry: id.application.clone().into(),
                    program,
                    args: vec![],
                    version: version.into(),
                    source: "msstore",
                    prefix: None,
                }));
            }
            // 注册表键绑定产品实例；只从该记录指定的目录取已签名的 GUI 程序。

            let script = format!(
                r#"$rows=@(foreach($h in 'HKCU:','HKLM:'){{foreach($k in 'SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall','SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall'){{$p=Join-Path (Join-Path $h $k) {}; if(Test-Path -LiteralPath $p){{Get-ItemProperty -LiteralPath $p | Select-Object Publisher,InstallLocation,DisplayVersion,WinGetPackageIdentifier,WinGetSourceIdentifier}}}}}}); ConvertTo-Json -InputObject $rows -Compress"#,
                quote(&id.application)
            );
            let (ok, raw) = host.run(powershell(script)?, 20).await?;
            if !ok {
                return Err("discoveryFailed");
            }
            let rows: Vec<serde_json::Value> =
                serde_json::from_str(&raw).map_err(|_| "discoveryFailed")?;
            let Some(row) = rows.first() else {
                return Ok(None);
            };
            if rows.len() != 1 || row["Publisher"] != id.publisher {
                return Err("unknownSource");
            }
            let path = PathBuf::from(row["InstallLocation"].as_str().ok_or("unknownSource")?)
                .join(&id.executable);
            if !path.is_absolute() {
                return Err("unknownSource");
            }
            let version = certificate_version(host, &path, &id.publisher).await?;
            let source = if row["WinGetPackageIdentifier"] == id.package
                && row["WinGetSourceIdentifier"] == "Microsoft.Winget.Source_8wekyb3d8bbwe"
            {
                "winget"
            } else {
                "verifiedDesktop"
            };
            Ok(Some(Client {
                entry: path.clone(),
                program: path,
                args: vec![],
                version,
                source,
                prefix: None,
            }))
        }
        "macos" => {
            let mut apps = vec![];
            if search.system {
                apps.push(PathBuf::from("/Applications"));
            }
            if let Some(home) = &search.home {
                apps.push(home.join("Applications"))
            }
            let mut found = None;
            for dir in apps {
                if !super::discovery::exists(&dir)? {
                    continue;
                }
                for item in std::fs::read_dir(dir).map_err(|_| "discoveryFailed")? {
                    let bundle = item.map_err(|_| "discoveryFailed")?.path();
                    if bundle.extension().is_none_or(|s| s != "app") {
                        continue;
                    }
                    let plist = bundle.join("Contents/Info.plist");
                    let field = |key: &str| {
                        let mut c = Command::new("/usr/bin/plutil");
                        c.args(["-extract", key, "raw", "-o", "-"]).arg(&plist);
                        c
                    };
                    let (ok, name) = host.run(field("CFBundleIdentifier"), 10).await?;
                    if !ok {
                        return Err("discoveryFailed");
                    }
                    if name.trim() != id.application {
                        continue;
                    }
                    if found.is_some() || !id.publisher.bytes().all(|b| b.is_ascii_alphanumeric()) {
                        return Err("unknownSource");
                    }
                    let mut sign = Command::new("/usr/bin/codesign");
                    sign.args(["--verify", "--strict", "-R"])
                        .arg(format!(
                            "=anchor apple generic and certificate leaf[subject.OU] = \"{}\"",
                            id.publisher
                        ))
                        .arg(&bundle);
                    let (ok, version) = host.run(field("CFBundleShortVersionString"), 10).await?;
                    if !ok || !host.run(sign, 20).await?.0 {
                        return Err("unknownSource");
                    }
                    let (ok, exe) = host.run(field("CFBundleExecutable"), 10).await?;
                    if !ok || exe.trim() != id.executable {
                        return Err("unknownSource");
                    }
                    let mut source = "verifiedDesktop";
                    if let Some(brew) = search.tool("brew") {
                        let mut list = Command::new(brew);
                        list.args(["list", "--cask", &id.package]);
                        let (installed, paths) = host.run(list, 20).await?;
                        let real = bundle.canonicalize().map_err(|_| "discoveryFailed")?;
                        if installed
                            && paths.lines().any(|line| {
                                Path::new(line.trim())
                                    .canonicalize()
                                    .is_ok_and(|p| p == real)
                            })
                        {
                            source = "homebrew";
                        }
                    }
                    let binary = bundle.join("Contents/MacOS").join(&id.executable);
                    found = Some(Client {
                        entry: bundle,
                        program: binary,
                        args: vec![],
                        source,
                        version: version.trim().into(),
                        prefix: None,
                    });
                }
            }
            Ok(found)
        }
        "linux" => {
            let Some(flatpak) = search.tool("flatpak") else {
                return Ok(None);
            };
            let mut found = None;
            for scope in ["--user", "--system"] {
                let mut cmd = Command::new(&flatpak);
                cmd.args([
                    "list",
                    scope,
                    "--app",
                    "--columns=application,origin,version",
                ]);
                let (ok, raw) = host.run(cmd, 20).await?;
                if !ok {
                    return Err("discoveryFailed");
                }
                for line in raw.lines() {
                    let fields: Vec<_> = line.split('\t').map(str::trim).collect();
                    if fields.first() != Some(&id.application.as_str()) {
                        continue;
                    }
                    if found.is_some()
                        || fields.len() != 3
                        || fields[1] != id.publisher
                        || id.application != id.package
                    {
                        return Err("unknownSource");
                    }
                    found = Some(Client {
                        entry: PathBuf::from(&id.application),
                        program: flatpak.clone(),
                        source: "flatpak",
                        args: vec![
                            "run".into(),
                            scope.into(),
                            format!("--command={}", id.executable),
                            id.application.clone(),
                        ],
                        prefix: Some(scope.into()),
                        version: fields[2].into(),
                    });
                }
            }
            Ok(found)
        }
        _ => Err("desktopAdapterMissing"),
    }
}

pub async fn change(search: &Search, target: &Target, installed: Option<&Client>) -> Result<()> {
    let id = identity(target)?;
    let host = host(search);
    let cmd = match host.os() {
        "windows" => {
            let mut cmd = Command::new(search.tool("winget").ok_or("updateUnavailable")?);
            let source = target
                .lifecycle
                .as_ref()
                .and_then(|p| p.channels.first())
                .ok_or("invalidManifest")?;
            cmd.args([
                if installed.is_some() {
                    "upgrade"
                } else {
                    "install"
                },
                "--id",
                &id.package,
                "--exact",
                "--source",
                source,
                "--version",
                &target.version,
                "--silent",
                "--disable-interactivity",
                "--accept-package-agreements",
                "--accept-source-agreements",
            ]);
            cmd
        }
        "macos" => {
            let brew = search.tool("brew").ok_or("updateUnavailable")?;
            let mut info = Command::new(&brew);
            info.args(["info", "--cask", "--json=v2", &id.package]);
            let (ok, raw) = host.run(info, 30).await?;
            if !ok {
                return Err("updateUnavailable");
            }
            let data: serde_json::Value =
                serde_json::from_str(&raw).map_err(|_| "unknownSource")?;
            let cask = &data["casks"][0];
            if cask["token"] != id.package
                || cask["version"] != target.version
                || installed.is_some() != cask["installed"].is_string()
            {
                return Err("updateUnavailable");
            }
            let mut cmd = Command::new(brew);
            cmd.args([
                if installed.is_some() {
                    "upgrade"
                } else {
                    "install"
                },
                "--cask",
                &id.package,
            ]);
            cmd
        }
        "linux" => {
            let flatpak = search.tool("flatpak").ok_or("updateUnavailable")?;
            let scope = installed
                .and_then(|c| c.prefix.as_deref())
                .and_then(Path::to_str)
                .unwrap_or("--user");
            let mut info = Command::new(&flatpak);
            info.args(["remote-info", scope, &id.publisher, &id.package]);
            let (ok, raw) = host.run(info, 30).await?;
            if !ok
                || !raw
                    .lines()
                    .filter_map(|l| l.trim().split_once(':'))
                    .any(|(k, v)| k == "Version" && v.trim() == target.version)
            {
                return Err("updateUnavailable");
            }
            let mut cmd = Command::new(flatpak);
            cmd.args([
                if installed.is_some() {
                    "update"
                } else {
                    "install"
                },
                scope,
                "--noninteractive",
                "-y",
            ]);
            if installed.is_none() {
                cmd.arg(&id.publisher);
            }
            cmd.arg(&id.package);
            cmd
        }
        _ => return Err("desktopAdapterMissing"),
    };
    // 渠道查询可能需要联网，提交时再次确认原安装实例。
    let latest = find(search, target).await?;
    if latest.as_ref() != installed {
        if let Some(c) = latest {
            let version = semver::Version::parse(&c.version).map_err(|_| "discoveryFailed")?;
            let (min, max) = target.bounds()?;
            if version >= min
                && max.is_none_or(|upper| version <= upper)
                && installed.is_none_or(|old| old.same_instance(&c))
            {
                return Ok(());
            }
        }
        return Err("instanceChanged");
    }
    host.update(cmd).await
}
