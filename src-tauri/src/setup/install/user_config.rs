use super::*;
use std::io::Write;
use zeroize::Zeroizing;

const FIELDS: [&str; 3] = ["model", "gateway", "credential"];
type Bytes = Zeroizing<Vec<u8>>;

fn read(path: &Path) -> Result<Option<Bytes>> {
    match fs::symlink_metadata(path) {
        Ok(m) if m.is_file() && m.len() <= 8 * 1024 * 1024 => fs::read(path)
            .map(|v| Some(Zeroizing::new(v)))
            .map_err(|_| "profileWrite"),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        _ => Err("profileWrite"),
    }
}

fn replace(path: &Path, expected: &Option<Bytes>, data: Option<&[u8]>) -> Result<()> {
    let dir = path.parent().ok_or("profileWrite")?;
    fs::create_dir_all(dir).map_err(|_| "profileWrite")?;
    if read(path)? != *expected {
        return Err("configConflict");
    }
    if let Some(data) = data {
        let mut file = tempfile::NamedTempFile::new_in(dir).map_err(|_| "profileWrite")?;
        file.write_all(data)
            .and_then(|_| file.as_file().sync_all())
            .map_err(|_| "profileWrite")?;
        if read(path)? != *expected {
            return Err("configConflict");
        }
        if expected.is_some() {
            file.persist(path).map_err(|_| "profileWrite")?;
        } else {
            file.persist_noclobber(path).map_err(|_| "configConflict")?;
        }
    } else if expected.is_some() {
        fs::remove_file(path).map_err(|_| "profileWrite")?;
    }
    Ok(())
}

#[derive(Clone)]
pub(super) struct Edit {
    path: PathBuf,
    before: Option<Bytes>,
    after: Option<Bytes>,
}

pub(super) struct Applied(Vec<Edit>);
impl Applied {
    pub(super) fn commit(mut self) {
        self.0.clear();
    }
}

impl Drop for Applied {
    fn drop(&mut self) {
        for e in self.0.iter().rev() {
            let _ = replace(&e.path, &e.after, e.before.as_ref().map(|v| v.as_slice()));
        }
    }
}

fn gemini_env_field(line: &str) -> bool {
    let name = line
        .trim()
        .trim_start_matches("export ")
        .split_once('=')
        .map(|(k, _)| k.trim());
    matches!(
        name,
        Some(
            "GOOGLE_GEMINI_BASE_URL"
                | "TOKEN_MATRIX_GEMINI_AUTH"
                | "GEMINI_API_KEY"
                | "GEMINI_MODEL"
        )
    )
}

fn helper_path() -> Result<PathBuf> {
    #[cfg(target_os = "linux")]
    if let Some(path) = std::env::var_os("APPIMAGE")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute() && p.is_file())
    {
        return Ok(path);
    }
    std::env::current_exe().map_err(|_| "profileWrite")
}

fn helper_command(platform: &str) -> Result<String> {
    let path = helper_path()?;
    let path = path.to_str().ok_or("profileWrite")?;
    #[cfg(windows)]
    let quoted = {
        if path.contains(['"', '%', '!', '$', '`', '\n', '\r']) {
            return Err("profileWrite");
        }
        format!("\"{}\"", path.replace('\\', "/"))
    };
    #[cfg(unix)]
    let quoted = format!("'{}'", path.replace('\'', "'\\''"));
    Ok(format!("{quoted} --client-credential {platform}"))
}

fn obj(value: &mut Value) -> Result<&mut serde_json::Map<String, Value>> {
    value.as_object_mut().ok_or("profileWrite")
}
fn section<'a>(value: &'a mut Value, name: &str) -> Result<&'a mut Value> {
    let sub = obj(value)?.entry(name).or_insert_with(|| json!({}));
    obj(sub)?;
    Ok(sub)
}

impl Installation {
    pub(super) fn user_home(&self) -> Result<&Path> {
        self.search
            .home
            .as_deref()
            .or(if cfg!(test) {
                Some(self.profile.as_path())
            } else {
                None
            })
            .filter(|p| p.is_absolute())
            .ok_or("profileWrite")
    }

    fn config_path(&self) -> Result<PathBuf> {
        if self.target.kind == "desktop" {
            let dir = self
                .target
                .lifecycle
                .as_ref()
                .and_then(|l| l.desktop.as_ref())
                .and_then(|d| d.config_directory.as_ref())
                .ok_or("desktopAdapterMissing")?;
            return Ok(self.user_home()?.join(dir).join(if self.engine == "codex" {
                "config.toml"
            } else {
                "settings.json"
            }));
        }
        let (variable, dir, file) = match self.engine {
            "claude" => ("CLAUDE_CONFIG_DIR", ".claude", "settings.json"),
            "codex" => ("CODEX_HOME", ".codex", "config.toml"),
            "gemini" => ("GEMINI_CLI_HOME", ".gemini", "settings.json"),
            _ => return Err("unsupportedTarget"),
        };
        let root = if cfg!(test) {
            None
        } else {
            std::env::var_os(variable).map(PathBuf::from)
        };
        let root = match root {
            Some(path) if self.engine == "gemini" => path.join(dir),
            Some(path) => path,
            None => self.user_home()?.join(dir),
        };
        if !root.is_absolute() {
            return Err("configConflict");
        }
        Ok(root.join(file))
    }

    pub(super) fn config_observation(&self) -> Value {
        match self
            .config_path()
            .and_then(|p| Ok((read(&p)?.is_some(), p)))
        {
            Ok((present, path)) => {
                let mut changed = vec![];
                for field in FIELDS {
                    match self.plan(Some(&[field.to_owned()])) {
                        Ok(edits) if edits.iter().any(|e| e.before != e.after) => {
                            changed.push(field)
                        }
                        Ok(_) => (),
                        Err(code) => {
                            return json!({"scope":"user","path":path,"fields":FIELDS,"error":code});
                        }
                    }
                }
                json!({"scope":"user","path":path,"present":present,"fields":FIELDS,"fieldsToMerge":changed})
            }
            Err(code) => json!({"scope":"user","error":code}),
        }
    }

    fn plan(&self, fields: Option<&[String]>) -> Result<Vec<Edit>> {
        let selected = |f: &str| fields.is_none_or(|fields| fields.iter().any(|v| v == f));
        if fields
            .is_some_and(|fs| fs.is_empty() || fs.iter().any(|f| !FIELDS.contains(&f.as_str())))
        {
            return Err("invalidToolArguments");
        }
        let path = self.config_path()?;
        let before = read(&path)?;
        let text = std::str::from_utf8(before.as_ref().map_or(&[], |b| b.as_slice()))
            .map_err(|_| "profileWrite")?;
        let base = self.target.connection.base_url.trim_end_matches('/');
        if !cfg!(test)
            && !matches!(
                base,
                "https://token-matrix.com" | "https://token-matrix.com/v1"
            )
        {
            return Err("piGateway");
        }
        let model = self.model();
        let mut edits = vec![];
        let updated = if self.engine == "codex" {
            use toml_edit::{DocumentMut, Item, Table, value};
            let mut doc: DocumentMut = text.parse().map_err(|_| "profileWrite")?;
            if selected("model") {
                doc["model"] = value(&model);
            }
            if selected("gateway") || selected("credential") {
                let providers = doc
                    .entry("model_providers")
                    .or_insert(Item::Table(Table::new()));
                let table = providers.as_table_like_mut().ok_or("profileWrite")?;
                let provider = table
                    .entry("token_matrix")
                    .or_insert(Item::Table(Table::new()));
                let provider = provider.as_table_like_mut().ok_or("profileWrite")?;
                if selected("gateway") {
                    provider.insert("name", value("Token Matrix"));
                    provider.insert(
                        "base_url",
                        value(format!("{}/v1", base.trim_end_matches("/v1"))),
                    );
                    provider.insert("wire_api", value("responses"));
                }
                if selected("credential") {
                    for k in [
                        "env_key",
                        "experimental_bearer_token",
                        "requires_openai_auth",
                        "http_headers",
                        "env_http_headers",
                        "aws",
                    ] {
                        provider.remove(k);
                    }
                    let mut auth = Table::new();
                    auth["command"] = value(helper_path()?.to_str().ok_or("profileWrite")?);
                    let mut args = toml_edit::Array::new();
                    args.push("--client-credential");
                    args.push(self.platform.as_str());
                    auth["args"] = value(args);
                    provider.insert("auth", Item::Table(auth));
                }
                if selected("gateway") {
                    doc["model_provider"] = value("token_matrix");
                }
            }
            doc.to_string()
        } else {
            let mut doc: Value = if before.is_none() {
                json!({})
            } else {
                serde_json::from_str(text.trim_start_matches('\u{feff}'))
                    .map_err(|_| "profileWrite")?
            };
            obj(&mut doc)?;
            if self.engine == "claude" {
                if selected("model") {
                    doc["model"] = json!(model);
                }
                let env = obj(section(&mut doc, "env")?)?;
                if selected("model") {
                    env.retain(|k, _| {
                        !(k.starts_with("ANTHROPIC_DEFAULT_") && k.contains("_MODEL"))
                            && !matches!(
                                k.as_str(),
                                "ANTHROPIC_MODEL" | "CLAUDE_CODE_SUBAGENT_MODEL"
                            )
                    });
                }
                if selected("gateway") {
                    for k in [
                        "CLAUDE_CODE_USE_BEDROCK",
                        "CLAUDE_CODE_USE_VERTEX",
                        "CLAUDE_CODE_USE_FOUNDRY",
                    ] {
                        env.remove(k);
                    }
                    env.insert("ANTHROPIC_BASE_URL".into(), json!(base));
                }
                if selected("credential") {
                    for k in [
                        "ANTHROPIC_AUTH_TOKEN",
                        "ANTHROPIC_API_KEY",
                        "ANTHROPIC_CUSTOM_HEADERS",
                        "CLAUDE_CODE_OAUTH_TOKEN",
                    ] {
                        env.remove(k);
                    }
                    doc["apiKeyHelper"] = json!(helper_command(&self.platform)?);
                }
            } else {
                if self.protocol() != "gemini" {
                    return Err("geminiNativeOnly");
                }
                if selected("model") {
                    section(&mut doc, "model")?["name"] = json!(model);
                }
                if selected("credential") {
                    let auth = section(section(&mut doc, "security")?, "auth")?;
                    auth["selectedType"] = json!("${TOKEN_MATRIX_GEMINI_AUTH:-gateway}");
                }
                if selected("gateway") {
                    let env_path = path.with_file_name(".env");
                    let previous = read(&env_path)?;
                    let raw = std::str::from_utf8(previous.as_ref().map_or(&[], |b| b.as_slice()))
                        .map_err(|_| "profileWrite")?;
                    let mut env = String::new();
                    for line in raw.lines() {
                        if gemini_env_field(line) {
                            continue;
                        }
                        env.push_str(line);
                        env.push('\n');
                    }
                    env.push_str(&format!(
                        "GOOGLE_GEMINI_BASE_URL={base}\nTOKEN_MATRIX_GEMINI_AUTH=gemini-api-key\n"
                    ));
                    if raw
                        .lines()
                        .filter(|line| gemini_env_field(line))
                        .eq(env.lines().filter(|line| gemini_env_field(line)))
                    {
                        env = raw.to_owned();
                    }
                    edits.push(Edit {
                        path: env_path,
                        before: previous,
                        after: Some(Zeroizing::new(env.into_bytes())),
                    });
                }
            }
            serde_json::to_string_pretty(&doc).map_err(|_| "profileWrite")? + "\n"
        };
        // 客户端可能自行重排配置。值相同时保留原文件的格式和注释。
        let unchanged = if before.is_none() {
            false
        } else if text == updated {
            true
        } else if self.engine == "codex" {
            let parse =
                |input: &str| toml_edit::de::from_str::<Value>(input).map_err(|_| "profileWrite");
            parse(text)? == parse(&updated)?
        } else {
            let parse = |input: &str| {
                serde_json::from_str::<Value>(input.trim_start_matches('\u{feff}'))
                    .map_err(|_| "profileWrite")
            };
            parse(text)? == parse(&updated)?
        };
        let after = if unchanged {
            before.clone()
        } else {
            Some(Zeroizing::new(updated.into_bytes()))
        };
        edits.push(Edit {
            path,
            before,
            after,
        });
        Ok(edits)
    }

    pub(super) fn check_user_connection(&self) -> Result<()> {
        if self
            .plan(None)?
            .iter()
            .any(|edit| edit.before != edit.after)
        {
            return Err("configConflict");
        }
        Ok(())
    }

    pub fn prepare_config(&self, fields: Option<&[String]>) -> Result<()> {
        let plan = self.plan(fields)?;
        // 所有互相依赖的连接字段须一起生效。Pi 可以省略已经正确的字段。
        let full = self.plan(None)?;
        for target in &full {
            let proposed = plan
                .iter()
                .find(|e| e.path == target.path)
                .map_or(&target.before, |e| &e.after);
            if proposed != &target.after {
                return Err("prerequisiteMissing");
            }
        }
        *self.pending_config.lock().unwrap() = Some(full);
        Ok(())
    }

    pub(super) fn apply_config(&self) -> Result<Applied> {
        let plan = self
            .pending_config
            .lock()
            .unwrap()
            .clone()
            .ok_or("prerequisiteMissing")?;
        let mut applied = Applied(vec![]);
        for edit in plan {
            let current = read(&edit.path)?;
            if current == edit.after {
                continue;
            }
            replace(
                &edit.path,
                &edit.before,
                edit.after.as_ref().map(|v| v.as_slice()),
            )?;
            applied.0.push(edit);
        }
        Ok(applied)
    }

    pub(super) fn normal_command(&self, instance: &Client) -> Result<Command> {
        let mut cmd = instance.command();
        cmd.current_dir(self.user_home()?);
        #[cfg(test)]
        {
            cmd.env("HOME", self.user_home()?)
                .env("USERPROFILE", self.user_home()?)
                .env("GEMINI_FORCE_FILE_STORAGE", "true");
            for var in [
                "CODEX_HOME",
                "CLAUDE_CONFIG_DIR",
                "GEMINI_CLI_HOME",
                "ANTHROPIC_AUTH_TOKEN",
                "ANTHROPIC_API_KEY",
                "ANTHROPIC_BASE_URL",
                "GEMINI_API_KEY",
                "GOOGLE_GEMINI_BASE_URL",
                "OPENAI_API_KEY",
            ] {
                cmd.env_remove(var);
            }
        }
        Ok(cmd)
    }
}

impl Installation {
    pub(super) fn check_environment(&self) -> Result<()> {
        if cfg!(test) {
            return Ok(());
        }
        let names: &[&str] = match self.engine {
            "claude" => &[
                "ANTHROPIC_AUTH_TOKEN",
                "ANTHROPIC_API_KEY",
                "ANTHROPIC_MODEL",
                "CLAUDE_CODE_OAUTH_TOKEN",
                "CLAUDE_CODE_USE_BEDROCK",
                "CLAUDE_CODE_USE_VERTEX",
                "CLAUDE_CODE_USE_FOUNDRY",
                "ANTHROPIC_CUSTOM_HEADERS",
            ],
            "gemini" => &[
                "GEMINI_API_KEY",
                "GEMINI_MODEL",
                "GEMINI_CLI_CUSTOM_HEADERS",
                "TOKEN_MATRIX_GEMINI_AUTH",
                "GOOGLE_GENAI_USE_VERTEXAI",
            ],
            _ => &[],
        };
        if names
            .iter()
            .any(|name| std::env::var_os(name).is_some_and(|v| !v.is_empty()))
        {
            return Err("configConflict");
        }
        let base_var = match self.engine {
            "gemini" => "GOOGLE_GEMINI_BASE_URL",
            "claude" => "ANTHROPIC_BASE_URL",
            _ => return Ok(()),
        };
        if std::env::var(base_var).is_ok_and(|v| {
            !v.is_empty()
                && v.trim_end_matches('/') != self.target.connection.base_url.trim_end_matches('/')
        }) {
            return Err("configConflict");
        }
        Ok(())
    }

    pub(super) async fn gemini_binding(
        &self,
        instance: &Client,
        key: &str,
        action: &str,
    ) -> Result<tokio::process::Child> {
        use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
        let [entry] = instance.args.as_slice() else {
            return Err("nativeCredentialUnavailable");
        };
        let settings = self.config_path()?;
        let mut cmd = Command::new(&instance.program);
        cmd.current_dir(self.user_home()?)
            .env_remove("NODE_OPTIONS")
            .env_remove("NODE_PATH")
            .args([
                "--input-type=module",
                "--eval",
                include_str!("../../../resources/pi/setup/gemini-credential.mjs"),
                "--",
                entry,
                action,
            ])
            .arg(&settings)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        #[cfg(windows)]
        cmd.creation_flags(0x08000000);
        #[cfg(test)]
        cmd.env("HOME", self.user_home()?)
            .env("USERPROFILE", self.user_home()?)
            .env("GEMINI_FORCE_FILE_STORAGE", "true");
        let mut child = cmd.spawn().map_err(|_| "nativeCredentialUnavailable")?;
        if action == "prepare" {
            let stdin = child.stdin.as_mut().ok_or("storage")?;
            let snapshot = |e: &Edit, bytes: &Option<Bytes>| -> Result<Value> {
                let text = std::str::from_utf8(bytes.as_ref().map_or(&[], |b| b.as_slice()))
                    .map_err(|_| "profileWrite")?;
                if e.path == settings {
                    let doc = if text.is_empty() {
                        Value::Null
                    } else {
                        serde_json::from_str(text.trim_start_matches('\u{feff}'))
                            .map_err(|_| "profileWrite")?
                    };
                    Ok(
                        json!({"auth":doc.pointer("/security/auth/selectedType"),"model":doc.pointer("/model/name")}),
                    )
                } else {
                    Ok(json!(
                        text.lines()
                            .filter(|line| gemini_env_field(line))
                            .collect::<Vec<_>>()
                    ))
                }
            };
            let mut request = json!({"key":key});
            {
                let plan = self.pending_config.lock().unwrap();
                for e in plan.as_deref().ok_or("prerequisiteMissing")? {
                    let name = if e.path == settings {
                        "settings"
                    } else {
                        "env"
                    };
                    request["previous"][name] = snapshot(e, &e.before)?;
                    request["installed"][name] = snapshot(e, &e.after)?;
                }
            }
            let bytes = Zeroizing::new(serde_json::to_vec(&request).map_err(|_| "storage")?);
            stdin.write_all(&bytes).await.map_err(|_| "storage")?;
            stdin.write_all(b"\n").await.map_err(|_| "storage")?;
        }
        let mut line = String::new();
        let stdout = child.stdout.take().ok_or("storage")?;
        tokio::time::timeout(
            Duration::from_secs(20),
            BufReader::new(stdout).read_line(&mut line),
        )
        .await
        .map_err(|_| "storage")?
        .map_err(|_| "storage")?;
        if line.trim() != "ready" {
            return Err("nativeCredentialUnavailable");
        }
        Ok(child)
    }

    pub fn gemini_marker(&self) -> PathBuf {
        self.cache.with_file_name("gemini-native-binding")
    }

    pub(super) fn prepare_gemini_marker(&self) -> Result<Applied> {
        let path = self.gemini_marker();
        let before = read(&path)?;
        let data = Zeroizing::new(serde_json::to_vec(&self.target).map_err(|_| "profileWrite")?);
        if before.as_ref() == Some(&data) {
            return Ok(Applied(vec![]));
        }
        replace(&path, &before, Some(&data))?;
        Ok(Applied(vec![Edit {
            path,
            before,
            after: Some(data),
        }]))
    }

    pub async fn remove_native_binding(&self) -> Result<()> {
        if !self.gemini_marker().try_exists().map_err(|_| "storage")? {
            return Ok(());
        }
        let _lock = self.lock()?;
        let Some(client) = self.discover().await? else {
            return Err("nativeCredentialUnavailable");
        };
        let mut proc = self.gemini_binding(&client, "", "remove").await?;
        if !proc.wait().await.map_err(|_| "storage")?.success() {
            return Err("storage");
        }
        fs::remove_file(self.gemini_marker()).map_err(|_| "storage")
    }
}

pub(super) async fn finish_binding(mut proc: tokio::process::Child) -> Result<()> {
    use tokio::io::AsyncWriteExt;
    proc.stdin
        .take()
        .ok_or("storage")?
        .write_all(b"commit\n")
        .await
        .map_err(|_| "storage")?;
    if proc.wait().await.map_err(|_| "storage")?.success() {
        Ok(())
    } else {
        Err("storage")
    }
}

pub(super) use crate::setup::credential::ActiveKey;
#[cfg(test)]
mod tests {
    use super::*;
    fn install(root: &Path, engine: &str) -> Installation {
        let (product, adapter, protocol) = match engine {
            "codex" => ("codex", "codex-cli-responses", "responses"),
            _ => ("claude-code", "claude-cli-messages", "messages"),
        };
        let target = serde_json::from_value(json!({"kind":"cli","os":"windows","arch":"x64","product":product,
            "adapter":adapter,"version":"1.0.0","connection":{"baseUrl":"https://token-matrix.com","protocol":protocol},
            "artifact":{"urls":["https://example.invalid/x"],"redirectOrigins":[],"sha256":"a".repeat(64),"install":{"operation":"copyExecutable"}}})).unwrap();
        Installation::new(target, engine, "new-model".into(), root, root.join("home")).unwrap()
    }

    #[test]
    fn user_profile_merge_keeps_other_settings_and_rejects_concurrent_edits() {
        let tmp = tempfile::tempdir().unwrap();
        for (engine, original) in [
            (
                "claude",
                r#"{"theme":"dark","env":{"ANTHROPIC_MODEL":"old","ANTHROPIC_AUTH_TOKEN":"hidden-fixture","X_KEEP":"keep"}}"#,
            ),
            (
                "codex",
                "# keep\nmodel='old'\n[model_providers.original]\nname='keep'\n",
            ),
        ] {
            let i = install(tmp.path(), engine);
            let path = i.config_path().unwrap();
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(&path, original).unwrap();
            assert!(
                !i.config_observation()
                    .to_string()
                    .contains("hidden-fixture")
            );
            assert!(i.prepare_config(Some(&["model".into()])).is_err());
            i.prepare_config(None).unwrap();
            fs::write(&path, format!("{original}\n")).unwrap();
            assert!(matches!(i.apply_config(), Err("configConflict")));
            fs::write(&path, original).unwrap();
            {
                let _applied = i.apply_config().unwrap();
                let result = fs::read_to_string(&path).unwrap();
                assert!(
                    result.contains("keep")
                        && result.contains("new-model")
                        && !result.contains("hidden-fixture")
                );
                if engine == "codex" {
                    let doc = result.parse::<toml_edit::DocumentMut>().unwrap();
                    assert_eq!(doc["model_provider"].as_str(), Some("token_matrix"));
                    assert_eq!(
                        doc["model_providers"]["token_matrix"]["auth"]["args"][1].as_str(),
                        Some("codex")
                    );
                }
            }
            assert_eq!(fs::read_to_string(&path).unwrap(), original);
            i.apply_config().unwrap().commit();
            let verified = fs::read(&path).unwrap();
            i.prepare_config(None).unwrap();
            i.apply_config().unwrap().commit();
            assert_eq!(fs::read(&path).unwrap(), verified);
            let current = String::from_utf8(verified).unwrap();
            fs::write(&path, format!("\n{current}\n")).unwrap();
            assert!(i.check_user_connection().is_ok());
            fs::write(&path, current.replace("new-model", "different-model")).unwrap();
            assert_eq!(i.check_user_connection(), Err("configConflict"));
        }
    }
}
