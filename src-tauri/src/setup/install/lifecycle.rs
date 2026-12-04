use super::*;

impl Installation {
    fn managed_valid(&self, store: &Path) -> Result<bool> {
        if !store.try_exists().map_err(|_| "artifactRead")? {
            return Ok(false);
        }
        let expected = fs::read_to_string(store.join("digest")).map_err(|_| "installedModified")?;
        if artifacts::tree_hash(&store.join("files"))? != expected {
            return Err("installedModified");
        }
        Ok(true)
    }

    pub(super) fn lock(&self) -> Result<fs::File> {
        let dir = self.store.parent().ok_or("storage")?.join(".locks");
        fs::create_dir_all(&dir).map_err(|_| "storage")?;
        let name = format!(
            "{:x}",
            Sha256::digest(format!("{}:{}", self.target.kind, self.target.product))
        );
        let file = fs::OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .read(true)
            .open(dir.join(name))
            .map_err(|_| "storage")?;
        file.try_lock().map_err(|_| "clientBusy")?;
        Ok(file)
    }

    // 仅在已授权任务开始或重试时恢复同一产品未完成的目录交换。
    pub fn recover(&self) -> Result<()> {
        let _guard = self.lock()?;
        let clients = self.store.parent().ok_or("storage")?;
        for item in fs::read_dir(clients).map_err(|_| "storage")? {
            let path = item.map_err(|_| "storage")?.path();
            let name = path.file_name().and_then(|s| s.to_str()).unwrap_or("");
            let ext = format!(".{}.previous", self.platform);
            let Some(id) = name.strip_suffix(&ext) else {
                continue;
            };
            if id.len() != 64
                || !id.bytes().all(|b| b.is_ascii_hexdigit())
                || !self.managed_valid(&path)?
            {
                return Err("managedRecovery");
            }
            let destination = clients.join(id);
            if self.managed_valid(&destination)? {
                fs::remove_dir_all(path).map_err(|_| "managedRecovery")?
            } else {
                fs::rename(path, destination).map_err(|_| "managedRecovery")?
            }
        }
        Ok(())
    }

    fn managed_client(&self, store: &Path, version: String) -> Client {
        let files = store.join("files");
        let program = files.join(self.bin_name());
        let args = if self.platform == "gemini" {
            vec![
                files
                    .join("package/bundle/gemini.js")
                    .to_string_lossy()
                    .into_owned(),
            ]
        } else {
            vec![]
        };
        Client {
            entry: program.clone(),
            source: "managed",
            version,
            program,
            args,
            prefix: Some(store.into()),
        }
    }

    pub(super) async fn discover(&self) -> Result<Option<Client>> {
        if self.target.kind == "desktop" {
            return desktop::find(&self.search, &self.target).await;
        }
        let clients = self.store.parent().ok_or("artifactRead")?;
        let root = clients.parent().ok_or("artifactRead")?;
        let legacy = root
            .parent()
            .ok_or("artifactRead")?
            .join("tools-v1/installs")
            .join(&self.platform);
        let bin = root.join("bin");
        let owns_command =
            match discovery::cli(&self.search, &self.platform, &self.target, &legacy, &bin).await {
                Ok(Some(c)) => return Ok(Some(c)),
                Ok(None) => false,
                Err("managedEntry") => true,
                Err(e) => return Err(e),
            };
        if self.managed_valid(&self.store)? && !owns_command {
            return Ok(Some(self.managed_record(&self.store).await?));
        }
        if !discovery::exists(clients)? {
            return if owns_command {
                Err("unknownSource")
            } else {
                Ok(None)
            };
        }
        let mut candidates = vec![];
        for dir in fs::read_dir(clients).map_err(|_| "discoveryFailed")? {
            let path = dir.map_err(|_| "discoveryFailed")?.path();
            let name = path.file_name().and_then(|s| s.to_str()).unwrap_or("");
            if name.ends_with(&format!(".{}.previous", self.platform)) {
                return Err("managedRecovery");
            }
            if name.len() != 64 || !name.bytes().all(|b| b.is_ascii_hexdigit()) {
                continue;
            }
            if !discovery::exists(&path.join("files").join(self.bin_name()))? {
                continue;
            }
            if self.platform == "gemini"
                && !discovery::exists(&path.join("files/package/bundle/gemini.js"))?
            {
                continue;
            }
            if !self.managed_valid(&path)? {
                continue;
            }
            let client = self.managed_record(&path).await?;
            if owns_command
                && fs::read(self.launcher_path(&bin)).map_err(|_| "unknownSource")?
                    == Self::launcher_body(&client)?.as_bytes()
            {
                return Ok(Some(client));
            }
            candidates.push((
                semver::Version::parse(&client.version).map_err(|_| "discoveryFailed")?,
                client,
            ));
        }
        if owns_command {
            return Err("unknownSource");
        }
        candidates.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.entry.cmp(&b.1.entry)));
        Ok(candidates.into_iter().next().map(|(_, c)| c))
    }

    async fn managed_record(&self, store: &Path) -> Result<Client> {
        let record = store.join("client.json");
        let version = if discovery::exists(&record)? {
            let info: Value =
                serde_json::from_slice(&fs::read(record).map_err(|_| "installedModified")?)
                    .map_err(|_| "installedModified")?;
            if info["product"] != self.target.product || info["kind"] != self.target.kind {
                return Err("installedModified");
            }
            info["version"]
                .as_str()
                .ok_or("installedModified")?
                .to_owned()
        } else if store == self.store {
            self.target.version.clone()
        } else {
            let mut cmd = self.managed_client(store, String::new()).command();
            cmd.arg("--version");
            let (ok, raw) = discovery::output(cmd, 15).await?;
            if !ok {
                return Err("discoveryFailed");
            }
            raw.split_whitespace()
                .find_map(|s| semver::Version::parse(s.trim_start_matches('v')).ok())
                .ok_or("discoveryFailed")?
                .to_string()
        };
        Ok(self.managed_client(store, version))
    }

    pub(super) fn compatible(&self, c: Option<&Client>) -> Result<bool> {
        let Some(c) = c else { return Ok(false) };
        let (min, max) = self.target.bounds()?;
        let actual = semver::Version::parse(&c.version).map_err(|_| "discoveryFailed")?;
        if max.is_some_and(|upper| actual > upper) {
            return Err("versionTooNew");
        }
        if actual < min {
            if !self.channel_enabled(c.source) {
                return Err("updateUnavailable");
            }
            return Err("upgradeRequired");
        }
        Ok(true)
    }

    pub(super) fn channel_enabled(&self, name: &str) -> bool {
        self.target
            .lifecycle
            .as_ref()
            .is_some_and(|p| p.channels.iter().any(|s| s == name))
    }
    pub async fn detected(&self) -> Result<bool> {
        self.compatible(self.discover().await?.as_ref())
    }

    pub async fn bind_instance(&self) -> Result<Client> {
        let c = self.discover().await?.ok_or("instanceChanged")?;
        self.compatible(Some(&c))?;
        self.finish_terminal(&c)?;
        *self.selected.lock().unwrap() = Some(c.clone());
        Ok(c)
    }
    pub(super) async fn bound_instance(&self) -> Result<Client> {
        let c = self.discover().await?.ok_or("instanceChanged")?;
        self.compatible(Some(&c))?;
        if self
            .selected
            .lock()
            .unwrap()
            .as_ref()
            .is_some_and(|old| old != &c)
        {
            return Err("instanceChanged");
        }
        Ok(c)
    }
    pub(super) async fn require_compatible(&self) -> Result<()> {
        if self.detected().await? {
            Ok(())
        } else {
            Err("instanceChanged")
        }
    }
    pub fn uses_system_installer(&self) -> bool {
        self.target.kind == "desktop"
            || self.search.system
                && (self.channel_enabled("native")
                    || self.channel_enabled("npm") && self.search.tool("node").is_some())
    }

    pub(super) async fn fresh_cli(&self) -> Result<()> {
        let cmd = if self.channel_enabled("native") {
            let stage = tempfile::tempdir().map_err(|_| "artifactWrite")?;
            let bin = stage.path().join(self.bin_name());
            self.apply_file(
                self.target.artifact.as_ref().ok_or("invalidManifest")?,
                stage.path(),
                &bin,
            )
            .await?;
            artifacts::executable(&bin)?;
            let cmd = discovery::native_installer(&bin, &self.target.version);
            if self.detected().await? {
                return Ok(());
            }
            discovery::update(cmd).await?;
            return Ok(());
        } else {
            let mut prefix_cmd = discovery::npm_cli(&self.search, None)?;
            prefix_cmd.args(["prefix", "-g"]);
            let (ok, value) = discovery::output(prefix_cmd, 15).await?;
            let prefix = PathBuf::from(value.trim());
            if !ok || !prefix.is_absolute() {
                return Err("unknownSource");
            }
            discovery::npm_command(&self.search, &self.platform, &self.target.version, &prefix)?
        };
        if self.detected().await? {
            return Ok(());
        }
        discovery::update(cmd).await?;
        Ok(())
    }

    pub async fn upgrade(&self, expected: &Client, log: &Diagnostics) -> Result<()> {
        let _guard = self.lock()?;
        let c = self.discover().await?.ok_or("instanceChanged")?;
        if !c.same_instance(expected) {
            return Err("instanceChanged");
        }
        match self.compatible(Some(&c)) {
            Ok(true) => return Ok(()),
            Err("upgradeRequired") => (),
            Err(e) => return Err(e),
            Ok(false) => return Err("instanceChanged"),
        }
        match c.source {
            "npm" | "native" => {
                let cmd = if c.source == "npm" {
                    discovery::npm_command(
                        &self.search,
                        &self.platform,
                        &self.target.version,
                        c.prefix.as_deref().ok_or("unknownSource")?,
                    )?
                } else {
                    discovery::native_installer(&c.program, &self.target.version)
                };
                discovery::update(cmd).await?;
            }
            "managed" => {
                if let Some(store) = &c.prefix {
                    self.prepare_store(store, Some(&c), log).await?
                } else {
                    let artifact = self.target.artifact.as_ref().ok_or("invalidManifest")?;
                    let temp =
                        tempfile::NamedTempFile::new_in(c.entry.parent().ok_or("unknownSource")?)
                            .map_err(|_| "artifactWrite")?;
                    let path = temp.into_temp_path();
                    if !matches!(artifact.install, Some(InstallFile::CopyExecutable)) {
                        return Err("updateUnavailable");
                    }
                    fs::copy(self.cached(&artifact.sha256).await?, &path)
                        .map_err(artifacts::write_error)?;
                    artifacts::executable(&path)?;
                    if self.discover().await?.as_ref() != Some(&c) {
                        return Err("instanceChanged");
                    }
                    let receipt = c
                        .entry
                        .with_file_name(format!(".version-{}", artifact.sha256));
                    fs::write(receipt, &self.target.version).map_err(|_| "artifactWrite")?;
                    path.persist(&c.entry).map_err(|_| "updaterBlocked")?;
                }
            }
            "winget" | "msstore" | "homebrew" | "flatpak" => {
                desktop::change(&self.search, &self.target, Some(&c)).await?
            }
            _ => return Err("updateUnavailable"),
        }
        let after = self.discover().await?.ok_or("instanceChanged")?;
        if !c.same_instance(&after) {
            return Err("instanceChanged");
        }
        self.compatible(Some(&after)).map_err(|e| {
            if e == "upgradeRequired" {
                "upgradeIncomplete"
            } else {
                e
            }
        })?;
        Ok(())
    }
    pub(super) fn terminal_journal(&self) -> PathBuf {
        self.cache
            .with_file_name(format!("terminal-{}.pending", self.platform))
    }
    pub(super) fn on_path(&self, c: &Client) -> bool {
        if !Self::has_terminal_entry(c) {
            return false;
        }
        let path = if c.source == "managed" && c.prefix.is_some() {
            self.launcher_path(&self.cache.with_file_name("bin"))
        } else {
            c.entry.clone()
        };
        path.is_file()
            && std::env::var_os("PATH").is_some_and(|s| {
                std::env::split_paths(&s).any(|d| Some(d.as_path()) == path.parent())
            })
    }
    // npm 在包装器丢失时仍能识别包内入口；该目录不能加入用户 PATH。
    fn has_terminal_entry(c: &Client) -> bool {
        c.source != "npm"
            || c.prefix.as_deref().is_some_and(|prefix| {
                let bin = if cfg!(windows) {
                    prefix.to_owned()
                } else {
                    prefix.join("bin")
                };
                c.entry.parent() == Some(bin.as_path())
            })
    }
    fn finish_terminal(&self, c: &Client) -> Result<()> {
        let journal = self.terminal_journal();
        if self.target.kind != "cli" {
            return Ok(());
        }
        if !Self::has_terminal_entry(c) {
            return Err("npmEntryMissing");
        }
        if !self.search.system {
            return Ok(());
        }
        if !self.on_path(c) {
            if c.source == "managed" && c.prefix.is_some() {
                self.expose_managed(c)?;
            } else {
                crate::setup::terminal::register(&c.entry).map_err(|_| "terminalEntry")?;
            }
        }
        if discovery::exists(&journal)? {
            fs::remove_file(journal).map_err(|_| "terminalEntry")?;
        }
        Ok(())
    }

    fn launcher_path(&self, bin: &Path) -> PathBuf {
        bin.join(if cfg!(windows) {
            format!("{}.cmd", self.platform)
        } else {
            self.platform.clone()
        })
    }
    fn launcher_body(client: &Client) -> Result<String> {
        let quoted = |value: &str| -> Result<String> {
            if value.contains(['\r', '\n', '"']) {
                return Err("artifactWrite");
            }
            Ok(if cfg!(windows) {
                format!("\"{}\"", value.replace('%', "%%"))
            } else {
                format!("'{}'", value.replace('\'', "'\\''"))
            })
        };
        let mut words = vec![quoted(client.program.to_str().ok_or("artifactWrite")?)?];
        for arg in &client.args {
            words.push(quoted(arg)?);
        }
        let invocation = words.join(" ");
        let body = if cfg!(windows) {
            format!("@echo off\r\nsetlocal DisableDelayedExpansion\r\n{invocation} %*\r\n")
        } else {
            format!("#!/bin/sh\nexec {invocation} \"$@\"\n")
        };
        Ok(body)
    }
    fn expose_managed(&self, client: &Client) -> Result<()> {
        use std::io::Write;
        let root = self
            .store
            .parent()
            .and_then(Path::parent)
            .ok_or("artifactWrite")?
            .join("bin");
        fs::create_dir_all(&root).map_err(|_| "artifactWrite")?;
        let entry = self.launcher_path(&root);
        let body = Self::launcher_body(client)?;
        if discovery::exists(&entry)? {
            if fs::read(&entry).map_err(|_| "unknownSource")? != body.as_bytes() {
                return Err("unknownSource");
            }
        } else {
            let mut temp = tempfile::NamedTempFile::new_in(&root).map_err(|_| "artifactWrite")?;
            temp.write_all(body.as_bytes())
                .map_err(|_| "artifactWrite")?;
            artifacts::executable(temp.path())?;
            temp.persist_noclobber(&entry)
                .map_err(|_| "instanceChanged")?;
        }
        crate::setup::terminal::register(&entry).map_err(|_| "terminalEntry")
    }
}
