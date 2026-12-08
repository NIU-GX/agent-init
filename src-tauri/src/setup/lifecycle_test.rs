use super::{
    Diagnostics, Result, catalog::Target, desktop, discovery::Search, install::Installation,
};
use serde_json::json;
use std::{
    fs,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};
use tokio::process::Command;

pub(super) fn cli(root: &Path, platform: &str, artifact: &[u8]) -> Installation {
    use sha2::{Digest, Sha256};
    let target:Target=serde_json::from_value(json!({
        "os":std::env::consts::OS,"arch":"x64","kind":"cli","product":"claude-code","adapter":"claude-cli-messages",
        "version":"2.2.0","lifecycle":{"minimum":"2.2.0","maximum":"2.2.2","channels":["npm","native","managed"]},
        "artifact":{"urls":["https://example.invalid/unused"],"redirectOrigins":[],"install":{"operation":"copyExecutable"},
          "sha256":format!("{:x}",Sha256::digest(artifact))},"connection":{"baseUrl":"https://token-matrix.com","protocol":"messages"}
    })).unwrap();
    Installation::new(
        target,
        platform,
        "fixture".into(),
        &root.join("setup"),
        root.join("profile"),
    )
    .unwrap()
}

fn node_dir() -> PathBuf {
    std::env::split_paths(&std::env::var_os("PATH").unwrap())
        .find(|p| {
            p.join(format!("node{}", std::env::consts::EXE_SUFFIX))
                .is_file()
        })
        .unwrap()
}

#[tokio::test]
async fn npm_upgrade_uses_original_prefix_and_rechecks_the_command() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let prefix = root.join("original");
    let dir = if cfg!(windows) {
        prefix.clone()
    } else {
        prefix.join("bin")
    };
    let modules = if cfg!(windows) {
        prefix.join("node_modules")
    } else {
        prefix.join("lib/node_modules")
    };
    let pkg = modules.join("@anthropic-ai/claude-code");
    let npm = dir.join("node_modules/npm/bin");
    fs::create_dir_all(&pkg).unwrap();
    fs::create_dir_all(&npm).unwrap();
    fs::write(
        pkg.join("package.json"),
        json!({"name":"@anthropic-ai/claude-code","bin":{"claude":"cli.js"},"version":"2.1.9"})
            .to_string(),
    )
    .unwrap();
    fs::write(
        pkg.join("cli.js"),
        "console.log(require('./package.json').version)",
    )
    .unwrap();
    fs::write(npm.join("npm-cli.js"),r#"
const fs=require("fs"),path=require("path");
const args=process.argv.slice(2), prefix=args[args.indexOf("--prefix")+1];
const root=path.join(prefix,process.platform==="win32"?"node_modules":"lib/node_modules","@anthropic-ai/claude-code");
const record=path.join(root,"package.json"), pkg=JSON.parse(fs.readFileSync(record));
if(args[0]==="ls") console.log(JSON.stringify({dependencies:{[pkg.name]:{version:pkg.version,path:root}}}));
else {
  if(args[0]!=="install" || !args.includes("--global") || !args.includes("@anthropic-ai/claude-code@2.2.0")) process.exit(5);
  fs.appendFileSync(path.join(prefix,"updates"),"1");pkg.version="2.2.0";fs.writeFileSync(record,JSON.stringify(pkg));
}
"#).unwrap();
    #[cfg(windows)]
    fs::write(
        dir.join("claude.cmd"),
        "node %~dp0/node_modules/@anthropic-ai/claude-code/cli.js",
    )
    .unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink(pkg.join("cli.js"), dir.join("claude")).unwrap();
    let mut install = cli(root, "claude", b"fixture");
    install.search.dirs = vec![dir.clone()];
    install.search.test_node =
        Some(node_dir().join(format!("node{}", std::env::consts::EXE_SUFFIX)));
    let before = install.inspect().await;
    assert!(before.needs_upgrade, "{:?}", before.installation_error);
    let client = before.installed_client.unwrap();
    assert_eq!(client.source, "npm");
    assert_eq!(client.prefix, Some(prefix.clone()));
    let log = Diagnostics::new(root);
    assert_eq!(install.install(&log).await, Err("upgradeRequired"));
    install.upgrade(&client, &log).await.unwrap();
    install.upgrade(&client, &log).await.unwrap();
    assert_eq!(fs::read(prefix.join("updates")).unwrap(), b"1");
    let result = install.inspect().await;
    assert_eq!(result.verified_installation, Some(true));
    assert!(client.same_instance(&result.installed_client.unwrap()));
    assert!(!root.join("setup/artifacts").exists());
    fs::remove_file(&client.entry).unwrap();
    let unlinked = install.inspect().await;
    assert_eq!(unlinked.verified_installation, Some(true));
    assert_eq!(unlinked.terminal_visible, Some(false));
    assert_eq!(install.bind_instance().await, Err("npmEntryMissing"));
    fs::write(
        pkg.join("package.json"),
        json!({"name":"@anthropic-ai/claude-code","bin":"cli.js","version":"3.0.0"}).to_string(),
    )
    .unwrap();
    assert_eq!(install.upgrade(&client, &log).await, Err("versionTooNew"));
    assert_eq!(
        install.inspect().await.installation_error,
        Some("versionTooNew")
    );
    install.target.lifecycle.as_mut().unwrap().maximum = None;
    install.upgrade(&client, &log).await.unwrap();
    assert_eq!(install.inspect().await.verified_installation, Some(true));
    assert_eq!(fs::read(prefix.join("updates")).unwrap(), b"1");
}

#[tokio::test]
async fn discovery_rechecks_after_missing_and_blocks_shadowed_or_changed_entries() {
    let root = tempfile::tempdir().unwrap();
    let source = root.path().join("version.rs");
    fs::write(&source, r#"fn main(){println!("2.2.0 (Claude Code)");}"#).unwrap();
    let binary = root
        .path()
        .join(format!("fixture{}", std::env::consts::EXE_SUFFIX));
    assert!(
        Command::new("rustc")
            .arg(source)
            .arg("-o")
            .arg(&binary)
            .status()
            .await
            .unwrap()
            .success()
    );
    let mut install = cli(root.path(), "claude", &fs::read(&binary).unwrap());
    let fallback = root.path().join(".local/bin");
    let first = root.path().join("first");
    fs::create_dir_all(&fallback).unwrap();
    fs::create_dir(&first).unwrap();
    install.search.home = Some(root.path().into());
    install.search.dirs = vec![first.clone(), fallback.clone()];
    let log = Diagnostics::new(root.path());
    assert_eq!(install.detected().await, Ok(false));
    let exe = format!("claude{}", std::env::consts::EXE_SUFFIX);
    fs::copy(binary, fallback.join(&exe)).unwrap();
    install.download(&log, &|_, _| {}).await.unwrap();
    install.install(&log).await.unwrap();
    assert!(!root.path().join("setup/artifacts").exists());
    assert_eq!(install.bind_instance().await.unwrap().source, "native");
    fs::write(first.join(&exe), b"unregistered").unwrap();
    assert_eq!(install.install(&log).await, Err("unknownSource"));
    assert_eq!(install.launch(None).await, Err("unknownSource"));
}

struct DesktopFixture {
    os: &'static str,
    home: PathBuf,
    version: Mutex<Option<String>>,
    changes: Mutex<usize>,
}
#[async_trait::async_trait]
impl desktop::Host for DesktopFixture {
    async fn update(&self, cmd: Command) -> Result<()> {
        assert!(self.run(cmd, 600).await?.0);
        Ok(())
    }
    fn os(&self) -> &str {
        self.os
    }
    async fn run(&self, cmd: Command, _seconds: u64) -> Result<(bool, String)> {
        let args = cmd
            .as_std()
            .get_args()
            .map(|s| s.to_string_lossy().into_owned())
            .collect::<Vec<_>>()
            .join(" ");
        let mut v = self.version.lock().unwrap();
        let version = v.as_deref().unwrap_or("");
        let value = if args.contains("Get-AppxPackage") {
            if v.is_some() {
                json!([{"Publisher":"VENDOR","InstallLocation":self.home,"Version":format!("{version}.0")}]).to_string()
            } else {
                "[]".into()
            }
        } else if args.contains("Get-ItemProperty") {
            if v.is_some() {
                json!([{"Publisher":"VENDOR","InstallLocation":self.home,"WinGetPackageIdentifier":"example.app","WinGetSourceIdentifier":"Microsoft.Winget.Source_8wekyb3d8bbwe"}]).to_string()
            } else {
                "[]".into()
            }
        } else if args.contains("Get-AuthenticodeSignature") {
            version.into()
        } else if args.contains("CFBundleIdentifier") {
            "example.app".into()
        } else if args.contains("CFBundleShortVersionString") {
            version.into()
        } else if args.contains("CFBundleExecutable") {
            "App".into()
        } else if args.contains("certificate leaf") {
            return Ok((true, String::new()));
        } else if args.starts_with("list --cask") {
            self.home
                .join("Applications/Test.app")
                .to_string_lossy()
                .into_owned()
        } else if args.starts_with("list --user") && v.is_some() {
            format!("example.app\tVENDOR\t{version}")
        } else if args.starts_with("list ") {
            String::new()
        } else if args.starts_with("info --cask") {
            json!({"casks":[{"token":"example.app","version":"2.0.0","installed":v.as_ref()}]})
                .to_string()
        } else if args.starts_with("remote-info") {
            String::from("Version: 2.0.0")
        } else if args.starts_with("install ")
            || args.starts_with("upgrade ")
            || args.starts_with("update ")
        {
            assert!(args.contains("example.app"));
            *self.changes.lock().unwrap() += 1;
            *v = Some("2.0.0".into());
            String::new()
        } else {
            panic!("unexpected desktop command {args}")
        };
        Ok((true, value))
    }
}

fn desktop_target(os: &str, channel: &str) -> Target {
    serde_json::from_value(json!({
        "kind":"desktop","os":os,"arch":"x64","product":"example-desktop","adapter":"example-desktop-messages","version":"2.0.0",
        "connection":{"baseUrl":"https://token-matrix.com","protocol":"messages"},
        "lifecycle":{"minimum":"2.0.0","maximum":"2.1.0","channels":[channel],
            "desktop":{"package":"example.app","publisher":"VENDOR","application":"example.app","executable":"App","configDirectory":".example"}}
    })).unwrap()
}

#[tokio::test]
async fn desktop_packages_use_the_selected_os_channel_and_identity() {
    for (os, channel) in [
        ("windows", "winget"),
        ("windows", "msstore"),
        ("macos", "homebrew"),
        ("linux", "flatpak"),
    ] {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let host = Arc::new(DesktopFixture {
            os,
            home: root.into(),
            version: Mutex::new(Some("1.0.0".into())),
            changes: Mutex::new(0),
        });
        fs::create_dir_all(root.join("Applications/Test.app")).unwrap();
        fs::write(root.join("App"), "GUI fixture").unwrap();
        for name in ["winget", "brew", "flatpak", "claude"] {
            fs::write(
                root.join(format!("{name}{}", std::env::consts::EXE_SUFFIX)),
                b"fixture",
            )
            .unwrap();
        }
        let mut install = Installation::new(
            desktop_target(os, channel),
            "example",
            "fixture".into(),
            &root.join("setup"),
            root.join("profile"),
        )
        .unwrap();
        install.search = Search {
            dirs: vec![root.into()],
            home: Some(root.into()),
            system: false,
            desktop_host: Some(host.clone()),
            test_node: None,
        };
        let log = Diagnostics::new(root);
        let before = install.inspect().await;
        assert!(
            before.needs_upgrade,
            "{os}: {:?}",
            before.installation_error
        );
        let c = before.installed_client.unwrap();
        assert_eq!(c.source, channel);
        install.upgrade(&c, &log).await.unwrap();
        install.install(&log).await.unwrap();
        assert!(install.detected().await.unwrap());
        assert_eq!(*host.changes.lock().unwrap(), 1);
        assert!(install.bind_instance().await.unwrap().same_instance(&c));
        *host.version.lock().unwrap() = Some("3.0.0".into());
        assert_eq!(install.upgrade(&c, &log).await, Err("versionTooNew"));
        if os != "macos" {
            *host.version.lock().unwrap() = None;
            assert_eq!(install.detected().await, Ok(false));
            install.install(&log).await.unwrap();
            assert_eq!(*host.changes.lock().unwrap(), 2);
        }
        let mut wrong = desktop_target(os, channel);
        wrong.adapter = "example-desktop-unregistered".into();
        assert!(matches!(
            Installation::new(
                wrong,
                "example",
                "fixture".into(),
                root,
                root.join("profile")
            ),
            Err("desktopAdapterMissing")
        ));
    }
}

#[tokio::test]
async fn desktop_probe_and_gui_use_the_same_registered_program() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let app = format!("App{}", std::env::consts::EXE_SUFFIX);
    let binary = root.join(&app);
    let source = root.join("client.rs");
    fs::write(
        &source,
        r##"
        use std::{env,fs,path::PathBuf};
        fn main(){
            let args:Vec<_>=env::args().skip(1).collect();
            if args.first().map(String::as_str)==Some("install"){
                assert_eq!(args,["install","2.0.0"]);
                fs::write(env::current_exe().unwrap().with_extension("updated"),"2.0.0").unwrap();
                return;
            }
            assert!(env::var_os("ANTHROPIC_AUTH_TOKEN").is_none());
            let profile=PathBuf::from(env::var_os("HOME").unwrap()).join(".example");
            assert!(profile.join("settings.json").is_file());
            if args.is_empty(){fs::write(profile.join("opened"),"ok").unwrap();return;}
            assert!(args.iter().any(|a|a=="-p"));
            println!("{}",r#"{"type":"result","subtype":"success","result":"OK"}"#);
        }
    "##,
    )
    .unwrap();
    assert!(
        Command::new("rustc")
            .arg(source)
            .arg("-o")
            .arg(&binary)
            .status()
            .await
            .unwrap()
            .success()
    );
    let cmd = super::discovery::native_installer(&binary, "2.0.0");
    assert!(super::discovery::output(cmd, 15).await.unwrap().0);
    assert_eq!(
        fs::read(binary.with_extension("updated")).unwrap(),
        b"2.0.0"
    );
    let mut target = desktop_target("windows", "winget");
    target
        .lifecycle
        .as_mut()
        .unwrap()
        .desktop
        .as_mut()
        .unwrap()
        .executable = app;
    let host = DesktopFixture {
        os: "windows",
        home: root.into(),
        version: Mutex::new(Some("1.0.0".into())),
        changes: Mutex::new(0),
    };
    let mut install = Installation::new(
        target,
        "example",
        "fixture".into(),
        &root.join("setup"),
        root.join("profile"),
    )
    .unwrap();
    install.search.desktop_host = Some(Arc::new(host));
    fs::write(
        root.join(format!("winget{}", std::env::consts::EXE_SUFFIX)),
        b"fixture",
    )
    .unwrap();
    install.search.dirs.push(root.into());
    let facts = install.inspect().await;
    assert!(facts.needs_upgrade);
    let client = facts.installed_client.unwrap();
    let log = Diagnostics::new(root);
    install.upgrade(&client, &log).await.unwrap();
    install.bind_instance().await.unwrap();
    install.configure().unwrap();
    install.verify("fixture-key", &log).await.unwrap();
    install.launch(None).await.unwrap();
    tokio::time::timeout(std::time::Duration::from_secs(5), async {
        while !install.profile.join(".example/opened").is_file() {
            tokio::time::sleep(std::time::Duration::from_millis(25)).await;
        }
    })
    .await
    .unwrap();
}
