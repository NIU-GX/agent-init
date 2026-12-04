import { at, bindKey, changedPaths, encodeConfig, fileKeyPlatform, keyPath, keyTemplate,
  matchesKeyConfig, parseConfig, renderEdit, setPath } from "./key-config.mjs";
import { isDeepStrictEqual } from "node:util";
import { createHash, randomUUID } from "node:crypto";
import { spawn } from "node:child_process";
import { createInterface } from "node:readline";
import { basename, dirname, isAbsolute, join } from "node:path";
import { chmod, lstat, mkdir, mkdtemp, readFile, rename, rm, symlink, writeFile } from "node:fs/promises";
import { homedir, tmpdir } from "node:os";
import { setTimeout as delay } from "node:timers/promises";
import {
  locateGemini,
  createRoute,
  previousBinding,
  hookFor,
  updateHook,
  routeDirectory,
} from "./gemini-binding.mjs";
import { agyProfiles, environmentFile, profileBlock, userEnvironment } from "./agy-environment.mjs";
import { identify } from "./identity.mjs";
import { execute, clientEnvironment, digest } from "./setup-runtime.mjs";

// 同一 Pi 会话始终绑定同一网关与 Key。切换候选模型时跳过已明确拒绝该分组的原生接口。
const rejectedGeminiGroups = new WeakSet();
const windows = process.platform === "win32";
const read = async (p) => {
  try {
    const stat = await lstat(p);
    if (!stat.isFile() || stat.size > 4 * 1024 * 1024) throw new Error("profileWrite");
    return await readFile(p, "utf8");
  } catch (e) {
    if (e.code === "ENOENT") return null;
    throw e;
  }
};
async function replace(path, before, after, preserveMode = false) {
  if ((await read(path)) !== before) throw new Error("configConflict");
  if (before === after) return;
  if (after === null) {
    await rm(path);
    return;
  }
  await mkdir(dirname(path), { recursive: true });
  const tmp = path + "." + randomUUID() + ".tmp";
  try {
    await writeFile(tmp, after, { flag: "wx", mode: 0o600 });
    if (preserveMode && before !== null) await chmod(tmp, (await lstat(path)).mode & 0o777);
    if ((await read(path)) !== before) throw new Error("configConflict");
    await rename(tmp, path);
  } finally {
    await rm(tmp, { force: true });
  }
}

// 只迁移旧版带本应用标记的入口。Unix 已打开的终端仍可通过同一路径执行原生程序。
async function migrateAgyLauncher(root, program) {
  const path = windows ? join(dirname(program), "agy.ps1") : join(root, "terminal", "antigravity", "agy");
  const marker = windows ? "\uFEFF# Token Matrix / Antigravity CLI\r\n" : "#!/bin/sh\n# Token Matrix / Antigravity CLI\n";
  const stat = await lstat(path).catch((error) => {
    if (error.code !== "ENOENT") throw error;
    return null;
  });
  if (!stat?.isFile() || stat.size > 64 * 1024) return;
  const before = await read(path);
  if (!before?.startsWith(marker)) return;
  if (windows) return replace(path, before, null);
  const tmp = path + "." + randomUUID();
  await symlink(program, tmp);
  try {
    if ((await read(path)) !== before) throw Error("configConflict");
    await rename(tmp, path);
  } finally {
    await rm(tmp, { force: true });
  }
}

function readState(ctx, path) {
  return windows && ctx.platform === "antigravity" && path === environmentFile(ctx.root)
    ? userEnvironment() : read(path);
}

async function replaceState(ctx, path, before, after) {
  if (windows && ctx.platform === "antigravity" && path === environmentFile(ctx.root)) {
    if (before !== after) userEnvironment(before, after);
    return;
  }
  await replace(path, before, after, ctx.platform === "antigravity" && isAgyProfile(path));
}

const isAgyProfile = (path) => !windows && typeof path === "string" && isAbsolute(path) &&
  [".bashrc", ".bash_profile", ".bash_login", ".profile", ".zshrc", "token-matrix-agy.fish"].includes(basename(path));

function configPaths(ctx) {
  const env = process.env;
  const e = engine(ctx);
  if (e === "antigravity") {
    const home = (windows ? env.USERPROFILE : env.HOME) || homedir();
    if (!isAbsolute(home)) throw Error("profileWrite");
    return [
      join(home, ".gemini", "config", "config.json"),
      join(home, ".gemini", "antigravity-cli", "settings.json"),
      join(ctx.root, "antigravity-gateway-binding.json"),
      environmentFile(ctx.root),
    ];
  }
  const desktopDir = ctx.target.lifecycle?.desktop?.configDirectory;
  const directory = desktopDir
    ? join(homedir(), desktopDir)
    : e === "codex"
      ? env.CODEX_HOME || join(homedir(), ".codex")
      : e === "claude"
        ? env.CLAUDE_CONFIG_DIR || join(homedir(), ".claude")
        : join(env.GEMINI_CLI_HOME || homedir(), ".gemini");
  if (!isAbsolute(directory)) throw new Error("profileWrite");
  return [
    join(directory, e === "codex" ? "config.toml" : "settings.json"),
    ...(e === "gemini" ? [join(directory, ".env")] : []),
  ];
}
function recordedProfiles(profiles) {
  if (!Array.isArray(profiles) || !profiles.every(isAgyProfile)) throw Error("configConflict");
  return profiles;
}

async function connectionPaths(ctx, install = false) {
  const paths = configPaths(ctx);
  if (ctx.platform !== "antigravity") return paths;
  const binding = parseJson(await read(paths[2]));
  const profiles = binding.format === "api-key" ? recordedProfiles(binding.profiles) : [];
  return [...paths, ...new Set([...profiles, ...(install ? agyProfiles() : [])])];
}
function engine(ctx) {
  if (ctx.platform === "antigravity") return "antigravity";
  return { messages: "claude", responses: "codex", gemini: "gemini" }[ctx.target.connection.protocol];
}
function helperCommand(ctx) {
  if (windows && /["%!$`\n\r]/.test(ctx.helper)) throw new Error("profileWrite");
  const path = windows
    ? '"' + ctx.helper.replaceAll("\\", "/") + '"'
    : "'" + ctx.helper.replaceAll("'", "'\\''") + "'";
  return path + " --client-credential " + ctx.platform;
}
function checkEnvironment(ctx, keyHash) {
  const e = engine(ctx);
  if (e === "antigravity") {
    if (Object.entries(process.env).some(([name, value]) =>
      /^AGY_LLM_GATEWAY_(URL|API_KEY|WIRE_PROTOCOL|MODELS|HEADERS|CA_CERT)$/i.test(name) && value))
      throw Error("configConflict");
    return;
  }
  const names =
    e === "claude"
      ? [
          "ANTHROPIC_AUTH_TOKEN",
          "ANTHROPIC_API_KEY",
          "ANTHROPIC_MODEL",
          "ANTHROPIC_CUSTOM_HEADERS",
          "CLAUDE_CODE_OAUTH_TOKEN",
          "CLAUDE_CODE_USE_BEDROCK",
          "CLAUDE_CODE_USE_VERTEX",
          "CLAUDE_CODE_USE_FOUNDRY",
        ]
      : e === "gemini"
        ? [
            "GEMINI_API_KEY",
            "GEMINI_MODEL",
            "TOKEN_MATRIX_GEMINI_AUTH",
            "GOOGLE_GENAI_USE_VERTEXAI",
            "GEMINI_CLI_CUSTOM_HEADERS",
          ]
        : [];
  for (const name of names) {
    const value = process.env[name];
    if (!value) continue;
    if (name === "ANTHROPIC_AUTH_TOKEN" && keyHash && checksum(value) === keyHash) continue;
    throw Error("configConflict");
  }
  const base = process.env[e === "claude" ? "ANTHROPIC_BASE_URL" : "GOOGLE_GEMINI_BASE_URL"];
  if (e !== "codex" && base && base.replace(/\/$/, "") !== ctx.binding.baseUrl.replace(/\/$/, ""))
    throw new Error("configConflict");
}
const parseJson = (raw) => JSON.parse((raw || "{}").replace(/^\uFEFF/, ""));
const routingLine =
  /^\s*(?:export\s+)?(?:GOOGLE_GEMINI_BASE_URL|TOKEN_MATRIX_GEMINI_AUTH|GEMINI_API_KEY|GEMINI_MODEL)\s*=/;
function routing(settings, env) {
  const data = parseJson(settings);
  return {
    settings: { auth: data.security?.auth?.selectedType ?? null, model: data.model?.name ?? null },
    env: (env || "").split(/\r?\n/).filter((s) => routingLine.test(s)),
  };
}
function checkConnection(ctx, texts, model, bridge, entry, keyHash) {
  checkEnvironment(ctx, keyHash);
  const e = engine(ctx),
    base = ctx.binding.baseUrl.replace(/\/$/, "");
  let valid = false;
  if (fileKeyPlatform(ctx.platform) && keyHash) {
    valid = matchesKeyConfig(ctx, parseConfig(ctx.platform, texts[0]), model, keyHash, checksum);
  } else if (e === "antigravity") {
    const settings = parseJson(texts[1]), marker = parseJson(texts[2]);
    const [url, key] = (texts[3] || "").split("\n");
    valid = ctx.binding.protocol === "gemini" && !parseJson(texts[0]).gateway?.enabled &&
      settings.modelProvider === "gemini" && marker.model === model &&
      url === new URL(base).origin && !!key && marker.keyHash === checksum(key) &&
      marker.format === "api-key" && marker.url === url && texts.length === 4 + recordedProfiles(marker.profiles).length &&
      marker.profiles.every((path, index) => texts[index + 4]?.includes(profileBlock(path, ctx.root)));
  } else if (e === "codex") {
    const data = Bun.TOML.parse(texts[0]);
    const provider = data.model_providers?.token_matrix;
    const auth = provider?.auth;
    valid =
      data.model === model &&
      data.model_provider === "token_matrix" &&
      provider?.base_url === base.replace(/\/v1$/, "") + "/v1" &&
      provider.wire_api === "responses" &&
      auth?.command === ctx.helper &&
      JSON.stringify(auth.args) === JSON.stringify(["--client-credential", ctx.platform]) &&
      [
        "env_key",
        "experimental_bearer_token",
        "http_headers",
        "env_http_headers",
        "aws",
        "requires_openai_auth",
      ].every((k) => !(k in provider));
  } else if (e === "claude") {
    const data = parseJson(texts[0]);
    valid =
      data.model === model &&
      data.env?.ANTHROPIC_BASE_URL === base &&
      data.apiKeyHelper === helperCommand(ctx) &&
      !Object.keys(data.env).some((k) =>
        /^(ANTHROPIC_(AUTH_TOKEN|API_KEY|CUSTOM_HEADERS|MODEL|DEFAULT_.*MODEL.*)|CLAUDE_CODE_(OAUTH_TOKEN|USE_BEDROCK|USE_VERTEX|USE_FOUNDRY|SUBAGENT_MODEL))$/.test(
          k,
        ),
      );
  } else if (e === "gemini") {
    const state = routing(...texts);
    valid =
      state.settings.model === model &&
      state.settings.auth === "${TOKEN_MATRIX_GEMINI_AUTH:-gateway}" &&
      state.env.length === 2 &&
      state.env.includes("GOOGLE_GEMINI_BASE_URL=" + (bridge ? "http://127.0.0.1:" + bridge.port : base)) &&
      state.env.includes("TOKEN_MATRIX_GEMINI_AUTH=gemini-api-key");
  }
  if (bridge) {
    const hook = hookFor(ctx.root, entry, bridge);
    const doc = parseJson(texts[0]);
    valid &&=
      doc.hooksConfig?.enabled !== false && doc.hooks?.BeforeModel?.some((g) => isDeepStrictEqual(g, hook));
  }
  if (!valid) throw new Error("configConflict");
}

// 只交付当前连接。模型编辑草稿时即便误删无关设置，也不能覆盖用户档案。
function unrelatedSettings(ctx, text) {
  const e = engine(ctx);
  const settings = parseJson(text);
  if (e === "antigravity") {
    delete settings.gateway;
    delete settings.models;
  } else {
    if (settings.model) {
      delete settings.model.name;
      if (!Object.keys(settings.model).length) delete settings.model;
    }
    if (settings.security?.auth) {
      delete settings.security.auth.selectedType;
      if (!Object.keys(settings.security.auth).length) delete settings.security.auth;
      if (!Object.keys(settings.security).length) delete settings.security;
    }
  }
  return settings;
}

const checksum = (text) => createHash("sha256").update(text).digest("hex");
// agy 首次运行会重排 JSON 并更新自己的插件设置。事务只拥有正在修改的连接字段。
function fieldHash(value) {
  if (value === undefined) return null;
  return checksum(JSON.stringify(value, (_, item) =>
    item && typeof item === "object" && !Array.isArray(item)
      ? Object.fromEntries(Object.keys(item).sort().map((name) => [name, item[name]]))
      : item,
  ));
}

function pendingPath(ctx) {
  return join(ctx.root, "connection-" + ctx.platform + ".pending");
}

function historyPath(ctx) {
  return join(ctx.root, "connection-" + ctx.platform + ".saved");
}

// 成功的事务接管当前 .bak；失败的事务仍由 recover 回滚。
async function keepBackups(ctx, saved) {
  const path = historyPath(ctx);
  const before = await read(path);
  const history = before ? JSON.parse(before) : {
    desktopDirectory: ctx.target.lifecycle?.desktop?.configDirectory ?? null,
    layers: [],
  };
  const last = history.layers.at(-1);
  if (last && (last.length !== saved.length || last.some((item, index) => item.path !== saved[index].path)))
    throw Error("configConflict");
  // 连续重新配置时只保留第一次的原件，避免额外保存已经生效的凭据。
  const continuous = last && !!last[0].keyHash === !!saved[0].keyHash && last.every((item, i) => item.after === saved[i].before);
  if (continuous) {
    for (const [i, item] of last.entries()) {
      item.after = saved[i].after;
      if (saved[i].keyHash) {
        item.keyHash = saved[i].keyHash;
        item.keyFields = { ...item.keyFields, ...saved[i].keyFields };
        delete item.removedKey;
      }
      if (saved[i].undoFields) item.undoFields = { ...item.undoFields, ...saved[i].undoFields };
    }
  } else {
    history.layers.push(saved);
  }
  history.committed = saved[0].id;
  await replace(path, before, JSON.stringify(history));
  await rm(pendingPath(ctx), { force: true });
  if (continuous) await removeBackups(saved);
}

function restoreText(item, original, current, platform, rollback = false) {
  if (current === original || (item.before === item.after && !item.removedKey)) return current;
  if ((current === null ? null : checksum(current)) === item.after) return original;
  if (item.keyFields && current !== null) {
    const doc = parseConfig(platform, current), baseline = parseConfig(platform, original);
    for (const [encoded, expected] of Object.entries(item.keyFields)) {
      const path = JSON.parse(encoded), value = at(doc, path), old = at(baseline, path);
      if (isDeepStrictEqual(value, old)) continue;
      const removed = item.removedKey && encoded === JSON.stringify(keyPath(platform)) && value === undefined;
      if (!removed && fieldHash(value) !== expected) {
        if (rollback) continue;
        throw Error("restoreConflict");
      }
      setPath(doc, path, old, baseline);
    }
    return isDeepStrictEqual(doc, baseline) ? original : renderEdit(platform, current, doc);
  }
  // 保留客户端自行写入的插件、主题等 JSON 字段。TOML 的注释与排版也属于用户。
  if (!item.undoFields || current === null) throw Error("restoreConflict");
  const doc = parseJson(current), old = parseJson(original);
  for (const [name, expected] of Object.entries(item.undoFields)) {
    if (isDeepStrictEqual(doc[name], old[name])) continue;
    if (fieldHash(doc[name]) !== expected) throw Error("restoreConflict");
    if (Object.hasOwn(old, name)) doc[name] = old[name];
    else delete doc[name];
  }
  return isDeepStrictEqual(doc, old) ? original : JSON.stringify(doc, null, 2) + "\n";
}

async function recoveryContext(root, platform, history) {
  const protocol = { codex: "responses", claude: "messages", antigravity: "gemini" }[platform];
  if (!protocol) throw Error("restoreConflict");
  const pending = history.layers ? null : await read(pendingPath({ root, platform }));
  const directory = history.desktopDirectory ?? (pending && JSON.parse(pending)[0]?.desktopDirectory) ?? null;
  if (directory !== null && !/^\.[a-z][a-z0-9-]{0,63}$/.test(directory)) throw Error("restoreConflict");
  return { root, platform, target: { connection: { protocol }, lifecycle: { desktop: { configDirectory: directory } } } };
}

export async function restoreConfig(root, platform) {
  const path = historyPath({ root, platform });
  let raw = await read(path);
  const history = parseJson(raw);
  const ctx = await recoveryContext(root, platform, history);
  await recover(ctx);
  if (!raw) return;
  const paths = configPaths(ctx);
  if (platform === "antigravity") paths.push(...recordedProfiles(history.layers.at(-1).slice(4).map(item => item.path)));
  let current = await Promise.all(paths.map(path => readState(ctx, path)));
  const plans = [];
  for (const layer of [...history.layers].reverse()) {
    if (layer.length !== paths.length && !(platform === "antigravity" && layer.length >= 3 && layer.length <= paths.length))
      throw Error("restoreConflict");
    const next = [...current];
    for (const [i, item] of layer.entries()) {
      if (item.path !== paths[i] || !/^[a-zA-Z0-9-]+$/.test(item.id)) throw Error("restoreConflict");
      const old = item.before === null ? null : await read(item.path + "." + item.id + ".bak");
      if (item.before !== null && (old === null || checksum(old) !== item.before)) throw Error("restoreConflict");
      next[i] = restoreText(item, old, current[i], platform);
    }
    plans.push({ before: current, after: next, layer });
    current = next;
  }
  // 所有层均通过冲突检查后才写入；每完成一层就提交进度，允许中断后重试。
  for (const { before, after, layer } of plans) {
    for (const [i, file] of paths.entries()) await replaceState(ctx, file, before[i], after[i]);
    history.layers.pop();
    const next = history.layers.length ? JSON.stringify(history) : null;
    await replace(path, raw, next);
    raw = next;
    await removeBackups(layer);
  }
}

// 桌面任务持有平台锁。仅当现值仍等于上次提交的草稿才回滚中断的写入。
async function recover(ctx) {
  const journal = pendingPath(ctx);
  const raw = await read(journal);
  if (!raw) return;
  const saved = JSON.parse(raw);
  const history = JSON.parse(await read(historyPath(ctx)) || "null");
  if (history && history.committed === saved[0]?.id) {
    await rm(journal);
    if (history.layers.at(-1)?.[0]?.id !== saved[0].id) await removeBackups(saved);
    return;
  }
  let paths = configPaths(ctx);
  // 旧版本中断的事务只包含 settings.json。
  const oldAgy = ctx.platform === "antigravity" && saved?.length === 1 && saved[0]?.path === paths[1];
  if (oldAgy) paths = [paths[1]];
  else if (ctx.platform === "antigravity" && saved?.length === 3) paths = paths.slice(0, 3);
  else if (ctx.platform === "antigravity" && Array.isArray(saved)) paths.push(...recordedProfiles(saved.slice(4).map(item => item.path)));
  if (!Array.isArray(saved) || saved.length !== paths.length) throw Error("configConflict");
  for (const [i, item] of saved.entries()) {
    if (paths[i] !== item.path || !/^[a-zA-Z0-9-]+$/.test(item.id)) throw Error("configConflict");
    const current = await readState(ctx, item.path);
    const matches = current !== null && checksum(current) === item.after;
    const backup = item.path + "." + item.id + ".bak";
    const removed = current === null && item.after === null && item.before !== null;
    if (!matches && !removed && (current === null || (!oldAgy && !item.fields && !item.keyFields))) continue;
    const original = item.before === null ? null : await read(backup);
    if (item.before !== null && (original === null || checksum(original) !== item.before))
      throw Error("configConflict");
    let restored = original;
    if (!matches && !removed && item.keyFields) {
      restored = restoreText(item, original, current, ctx.platform, true);
    } else if (!matches && !removed) {
      const doc = parseJson(current), old = parseJson(original);
      if (oldAgy) {
        if (!isDeepStrictEqual(doc, { ...old, modelProvider: "gemini" })) continue;
      } else {
        let changed = false;
        for (const [field, hash] of Object.entries(item.fields)) {
          if (fieldHash(doc[field]) !== hash || isDeepStrictEqual(doc[field], old[field])) continue;
          if (Object.hasOwn(old, field)) doc[field] = old[field];
          else delete doc[field];
          changed = true;
        }
        if (!changed && !isDeepStrictEqual(doc, old)) continue;
        if (!isDeepStrictEqual(doc, old)) restored = JSON.stringify(doc, null, 2) + "\n";
      }
    }
    await replaceState(ctx, item.path, current, restored);
  }
  await discard(ctx, saved);
}
async function discard(ctx, saved) {
  await rm(pendingPath(ctx), { force: true });
  await removeBackups(saved);
}
async function removeBackups(saved) {
  for (const item of saved) await rm(item.path + "." + item.id + ".bak", { force: true }).catch(() => {});
}
async function savePending(ctx, files, texts) {
  const saved = [];
  try {
    for (const [i, file] of files.entries()) {
      if ((await readState(ctx, file.path)) !== file.before) throw Error("configConflict");
      const item = {
        path: file.path,
        id: randomUUID(),
        before: file.before === null ? null : checksum(file.before),
        after: texts[i] === null ? null : checksum(texts[i]),
        ...(ctx.platform === "antigravity" && i < 2 && texts[i] !== null && {
          fields: Object.fromEntries((i === 0 ? ["gateway", "models"] : ["modelProvider"])
            .map((name) => [name, fieldHash(parseJson(texts[i])[name])])),
        }),
      };
      if (fileKeyPlatform(ctx.platform)) {
        const old = parseConfig(ctx.platform, file.before), after = parseConfig(ctx.platform, texts[i]);
        item.desktopDirectory = ctx.target.lifecycle?.desktop?.configDirectory ?? null;
        const credentialPath = keyPath(ctx.platform);
        item.keyHash = checksum(at(after, credentialPath));
        item.keyFields = Object.fromEntries(changedPaths(old, after)
          .map(path => [JSON.stringify(path), fieldHash(at(after, path))]));
        item.keyFields[JSON.stringify(credentialPath)] = fieldHash(at(after, credentialPath));
      } else if (ctx.platform === "antigravity" && i < 3) {
        const old = parseJson(file.before), after = parseJson(texts[i]);
        const keys = [...new Set([...Object.keys(old), ...Object.keys(after)])];
        item.undoFields = Object.fromEntries(keys.filter(k => !isDeepStrictEqual(old[k], after[k]))
          .map(k => [k, fieldHash(after[k])]));
      }
      if (file.before !== null)
        await writeFile(file.path + "." + item.id + ".bak", file.before, { flag: "wx", mode: 0o600 });
      saved.push(item);
    }
    await replace(pendingPath(ctx), null, JSON.stringify(saved));
    return saved;
  } catch (error) {
    for (const item of saved) await rm(item.path + "." + item.id + ".bak", { force: true });
    throw error;
  }
}

function connectionDraft(ctx, originals) {
  const e = engine(ctx);
  if (fileKeyPlatform(ctx.platform)) {
    return [encodeConfig(ctx.platform, keyTemplate(ctx, ctx.binding.model))];
  }
  const doc = parseJson(originals[0]);
  if (e === "antigravity") return [JSON.stringify({modelProvider: "gemini"}, null, 2)];
  const gateway = (originals[1] || "")
    .split(/\r?\n/)
    .filter((line) => /^\s*(?:export\s+)?GOOGLE_GEMINI_BASE_URL\s*=/.test(line));
  return [
    JSON.stringify(
      {
        model: { name: doc.model?.name },
        security: { auth: { selectedType: doc.security?.auth?.selectedType } },
      },
      null,
      2,
    ),
    gateway.join("\n"),
  ];
}

async function mergeDrafts(ctx, files, model) {
  if (engine(ctx) === "antigravity") {
    const draft = parseJson(await read(files[0].draft));
    if (!isDeepStrictEqual(draft, {modelProvider: "gemini"})) throw Error("configConflict");
    const key = process.env.TOKEN_MATRIX_API_KEY;
    if (!key || !/^[!-~]+$/.test(key)) throw Error("storage");
    const url = new URL(ctx.binding.baseUrl).origin;
    const old = parseJson(files[2].before), config = parseJson(files[0].before);
    let gatewayText = files[0].before;
    const gateway = config.gateway;
    const legacyKey = (value) => old.format !== "api-key" && typeof value === "string" && checksum(value) === old.keyHash;
    if (gateway?.enabled && !legacyKey(gateway.apiKey)) throw Error("configConflict");
    if (gateway && legacyKey(gateway.apiKey)) {
      gateway.enabled = false;
      delete gateway.apiKey;
      for (const [name, value] of Object.entries(gateway.customHeaders || {})) {
        if (name.toLowerCase() === "x-goog-api-key" && legacyKey(value)) delete gateway.customHeaders[name];
      }
      gatewayText = JSON.stringify(config, null, 2) + "\n";
    }
    const [oldUrl, oldKey] = (files[3].before || "").split("\n");
    if ((oldUrl && oldUrl !== url && oldUrl !== old.url) ||
        (oldKey && oldKey !== key && checksum(oldKey) !== old.keyHash)) throw Error("configConflict");
    const settings = parseJson(files[1].before);
    settings.modelProvider = "gemini";
    const profiles = files.slice(4).map((file) => file.path);
    const createdProfiles = files.slice(4).filter(({path, before}) =>
      before === null || old.createdProfiles?.includes(path)).map(({path}) => path);
    const marker = { format: "api-key", url, keyHash: checksum(key), model, profiles, createdProfiles,
      keepUrl: oldUrl === url && (old.format !== "api-key" || old.keepUrl === true),
      keepKey: oldKey === key && (old.format !== "api-key" || old.keepKey === true) };
    return [gatewayText, JSON.stringify(settings, null, 2) + "\n", JSON.stringify(marker), url + "\n" + key + "\n",
      ...files.slice(4).map(({ path, before }) => {
        const block = profileBlock(path, ctx.root);
        if (before?.includes(block)) return before;
        if (before?.includes("# Token Matrix: Antigravity CLI")) throw Error("configConflict");
        return (before || "") + block;
      })];
  }
  const texts = await Promise.all(files.map((f) => read(f.draft)));
  if (texts.some((t) => t === null)) throw Error("profileWrite");
  // 配置草稿仅包含连接字段。无关字段及已有密钥始终留在扩展内部。
  const before = files[0].before;
  if (fileKeyPlatform(ctx.platform)) {
    return [bindKey(ctx, before, texts[0], model, process.env.TOKEN_MATRIX_API_KEY)];
  }
  if (Object.keys(unrelatedSettings(ctx, texts[0])).length) throw Error("configConflict");
  const draft = parseJson(texts[0]), original = parseJson(before);
  original.model = { ...original.model, name: draft.model?.name };
  original.security ??= {};
  original.security.auth = { ...original.security.auth, selectedType: draft.security?.auth?.selectedType };
  const lines = texts[1].split(/\r?\n/).filter(Boolean);
  if (lines.some((line) => !routingLine.test(line))) throw Error("configConflict");
  const env = (files[1].before || "")
    .trimEnd()
    .split(/\r?\n/)
    .filter((line) => !routingLine.test(line));
  return [JSON.stringify(original, null, 2) + "\n", env.concat(lines).join("\n") + "\n"];
}

export async function drafts(ctx, workspace) {
  await recover(ctx);
  const files = [];
  const dir = await mkdtemp(join(workspace, "config-"));
  const paths = await connectionPaths(ctx, true);
  const originals = await Promise.all(paths.map((path) => readState(ctx, path)));
  const values = connectionDraft(ctx, originals);
  for (const [i, path] of paths.entries()) {
    const draft = values[i] === undefined ? null : join(dir, ctx.platform === "antigravity" ? "settings.json" : basename(path));
    if (draft) await writeFile(draft, values[i], { mode: 0o600 });
    files.push({ path, draft, before: originals[i] });
  }
  return {
    files,
    info: {
      drafts: files.map((f) => f.draft).filter(Boolean),

      binding: ctx.binding,
    },
  };
}

async function startGemini(entry, ctx, files, texts, key, signal, bridge, hook) {
  if (!entry.script) throw new Error("nativeCredentialUnavailable");
  const env = clientEnvironment();
  delete env.NODE_OPTIONS;
  delete env.NODE_PATH;
  const helper = await readFile(new URL("./gemini-credential.mjs", import.meta.url), "utf8");
  const child = spawn(
    entry.program,
    ["--input-type=module", "--eval", helper, "--", entry.script, "prepare", files[0].path],
    { env, windowsHide: true, stdio: ["pipe", "pipe", "ignore"] },
  );
  child.stdin.on("error", () => {});
  const ended = new Promise((resolve) => {
    child.once("error", () => resolve(false));
    child.once("exit", (code) => resolve(code === 0));
  });
  const lines = createInterface({ input: child.stdout })[Symbol.asyncIterator]();
  const abort = () => child.stdin.end();
  signal?.addEventListener("abort", abort, { once: true });
  child.stdin.write(
    JSON.stringify({
      key,
      bridge: bridge && {
        ...bridge,
        gateway: ctx.binding.baseUrl,
        model: parseJson(texts[0]).model.name,
        script: entry.script,
      },
      hook,
      previous: { ...routing(...files.map((f) => f.before)),
        settingsAbsent: files[0].before === null, envAbsent: files[1].before === null },
      installed: routing(...texts),
    }) + "\n",
  );
  const timer = setTimeout(() => child.kill(), 20000);
  try {
    if ((await lines.next()).value !== "ready") throw new Error("nativeCredentialUnavailable");
  } catch (error) {
    abort();
    throw error;
  } finally {
    clearTimeout(timer);
  }
  return async (commit) => {
    signal?.removeEventListener("abort", abort);
    if (!child.stdin.writableEnded) child.stdin.end(commit ? "commit\n" : "");
    if (!(await ended)) throw new Error("nativeCredentialUnavailable");
  };
}

function selectedModel(ctx, params) {
  const model =
    params.candidate == null
      ? ctx.binding.model
      : ctx.candidates.find((c) => c.candidate === params.candidate)?.model;
  if (!model) throw new Error("invalidCandidate");
  return model;
}

export async function prepareGemini(ctx, workspace, params, signal, progress) {
  const entry = params.program && params.script ? params : await locateGemini(ctx);
  if (!entry) return null;
  const model = selectedModel(ctx, params);
  progress({ phase: "configure", ...(!params.program && { preparation: "reuse" }) });
  const stage = await drafts(ctx, workspace);
  await Promise.all([
    writeFile(
      stage.info.drafts[0],
      JSON.stringify({
        model: { name: model },
        security: { auth: { selectedType: "${TOKEN_MATRIX_GEMINI_AUTH:-gateway}" } },
      }),
    ),
    writeFile(
      stage.info.drafts[1],
      "GOOGLE_GEMINI_BASE_URL=" + ctx.binding.baseUrl + "\nTOKEN_MATRIX_GEMINI_AUTH=gemini-api-key\n",
    ),
  ]);
  return verifyClient(ctx, stage, { ...entry, candidate: params.candidate }, signal, progress);
}

export async function verifyClient(ctx, stage, params, signal, progress = () => {}) {
  if (!stage) throw new Error("connectionFilesRequired");
  const { files } = stage;
  const model = selectedModel(ctx, params);
  const texts = await mergeDrafts(ctx, files, model);
  if (!fileKeyPlatform(ctx.platform) && !isDeepStrictEqual(unrelatedSettings(ctx, files[0].before), unrelatedSettings(ctx, texts[0])))
    throw Error("configConflict");
  if (files.length === 2) {
    const unrelated = (text) => (text || "").split(/\r?\n/).filter((s) => s.trim() && !routingLine.test(s));
    if (!isDeepStrictEqual(unrelated(files[1].before), unrelated(texts[1]))) throw Error("configConflict");
  }
  const keyHash = fileKeyPlatform(ctx.platform) ? checksum(process.env.TOKEN_MATRIX_API_KEY) : undefined;
  checkConnection(ctx, texts, model, undefined, undefined, keyHash);
  const entry = await identify(ctx, params.program, params.script, signal, params.version);
  const args = entry.script ? [entry.script] : [...(entry.probeArgs ?? entry.args ?? [])];
  let found = entry.version;
  if (!found) {
    const version = await execute(entry.program, [...args, "--version"], { signal, timeout: 20000 });
    if (version.code === 0) found = version.stdout.match(/\b(\d+\.\d+\.\d+)(?:\s|$)/)?.[1];
  }
  const compare = (a, b) => a.localeCompare(b, "en", { numeric: true });
  if (
    !found ||
    compare(found, ctx.target.lifecycle?.minimum ?? ctx.target.version) < 0 ||
    (!(ctx.target.kind === "cli" && ["claude-code", "antigravity-cli"].includes(ctx.target.product)) &&
      compare(found, ctx.target.lifecycle?.maximum ?? ctx.target.version) > 0)
  )
    throw new Error("versionMismatch");
  const gemini = engine(ctx) === "gemini";
  const previous = gemini ? await previousBinding(ctx.root) : null;
  if (previous && previous.settings !== files[0].path) throw Error("configConflict");
  const allowed =
    gemini && ctx.target.adapter === "gemini-cli-generative-ai"
      ? [...new Set(ctx.target.connection.fallbackProtocols || [])].filter((p) =>
          ["openai-responses", "openai-completions"].includes(p),
        )
      : [];
  const preferred = previous?.entry?.bridge?.protocol || ctx.piProtocol;
  if (allowed.includes(preferred)) allowed.sort((a, b) => Number(b === preferred) - Number(a === preferred));
  const oldHook = previous?.entry?.bridge ? hookFor(ctx.root, previous.entry, previous.entry.bridge) : null;
  const protocols =
    allowed.length && rejectedGeminiGroups.has(ctx)
      ? allowed
      : previous?.entry?.model === model && allowed.includes(previous.entry.bridge?.protocol)
        ? [...allowed, "gemini"]
        : ["gemini", ...allowed];
  let last;
  for (const [index, protocol] of protocols.entries()) {
    signal?.throwIfAborted();
    const bridge = protocol === "gemini" ? null : await createRoute(ctx, entry, model, protocol);
    const values = [...texts];
    let success = false;
    try {
      const hook = bridge ? hookFor(ctx.root, entry, bridge) : null;
      if (oldHook || hook) values[0] = updateHook(values[0], oldHook, hook);
      if (bridge)
        values[1] = values[1].replace(
          /^GOOGLE_GEMINI_BASE_URL=.*$/m,
          "GOOGLE_GEMINI_BASE_URL=http://127.0.0.1:" + bridge.port,
        );
      progress({
        phase: "verify",
        protocol: gemini ? protocol : ctx.binding.protocol,
        model,
        attempt: index + 1,
        previousCause: last?.message,
      });
      const verified = await probeClient(
        ctx,
        files,
        values,
        model,
        entry,
        args,
        signal,
        bridge,
        hook,
      );
      success = true;
      if (previous?.entry?.bridge)
        await rm(routeDirectory(ctx.root, previous.entry.bridge.id), { recursive: true, force: true }).catch(
          () => {},
        );
      return verified;
    } catch (e) {
      last = e;
      if (allowed.length && protocol === "gemini" && e.message === "geminiKeyGroup")
        rejectedGeminiGroups.add(ctx);
      if (
        !gemini ||
        signal?.aborted ||
        (protocol === "gemini"
          ? e.message !== "geminiKeyGroup"
          : !["clientExit", "probeResponse", "probeModel", "bridgeUnavailable"].includes(e.message))
      )
        throw e;
    } finally {
      if (!success && bridge) await rm(routeDirectory(ctx.root, bridge.id), { recursive: true, force: true });
    }
  }
  if (gemini && allowed.length) throw Error("geminiRecoveryFailed");
  throw last;
}

async function probeClient(ctx, files, texts, model, entry, baseArgs, signal, bridge, hook) {
  const args = [...baseArgs];
  // Gemini 向上寻找最近的 .gemini/.env。在选定的用户目录下建空项目，确保读取本次绑定。
  const probeRoot = engine(ctx) === "gemini" ? dirname(dirname(files[0].path)) : tmpdir();
  await mkdir(probeRoot, { recursive: true });
  const temp = await mkdtemp(join(probeRoot, ".setup-probe-"));
  let saved, finishGemini;
  try {
    signal?.throwIfAborted();
    saved = await savePending(ctx, files, texts);
    for (const [i, file] of files.entries()) {
      if (ctx.platform === "antigravity" && i >= 3) break;
      await replace(file.path, file.before, texts[i]);
    }
    const env = clientEnvironment(),
      e = engine(ctx);
    if (e === "gemini")
      finishGemini = await startGemini(
        entry,
        ctx,
        files,
        texts,
        process.env.TOKEN_MATRIX_API_KEY,
        signal,
        bridge,
        hook,
      );
    const challenge = "OK-" + randomUUID().slice(0, 8);
    const prompt = "Reply with only " + challenge;
    const route = bridge && routeDirectory(ctx.root, bridge.id);
    if (route) await writeFile(join(route, "challenge"), checksum(challenge), { mode: 0o600 });
    if (e === "antigravity") {
      env.GEMINI_API_KEY = process.env.TOKEN_MATRIX_API_KEY;
      env.GOOGLE_GEMINI_BASE_URL = new URL(ctx.binding.baseUrl).origin;
      args.push("--model", "gemini-api://" + model, "-p", prompt, "--output-format", "json", "--print-timeout", "75s");
    } else if (e === "codex")
      args.push("exec", "--ephemeral", "--skip-git-repo-check", "--sandbox", "read-only", "--json", prompt);
    else if (e === "claude")
      args.push(
        "-p",
        prompt,
        "--output-format",
        "json",
        "--tools",
        "",
        "--no-session-persistence",
        "--strict-mcp-config",
      );
    else {
      const policy = join(temp, "deny.toml");
      await writeFile(policy, '[[rule]]\ntoolName = "*"\ndecision = "deny"\npriority = 999\n');
      env.GEMINI_CLI_TRUST_WORKSPACE = "true";
      args.push("--policy", policy, "--skip-trust", "-p", prompt, "--output-format", "json");
    }
    const cwd = join(temp, "work");
    await mkdir(cwd);
    const { code, stdout, stderr } = await execute(entry.probe ?? entry.program, args, {
      cwd, signal, timeout: 90000, env,
    });
    const result = code === 0 && e !== "codex" ? JSON.parse(stdout) : undefined;
    if (code !== 0 || result?.error || result?.is_error) {
      const info = stdout + stderr;
      if (/api key group platform is not gemini/i.test(info)) throw new Error("geminiKeyGroup");
      if (/invalid.api.key|unauthorized|\b401\b/i.test(info)) throw new Error("probeAuth");
      if (/permission.denied|forbidden|\b403\b/i.test(info)) throw new Error("probePermission");
      if (/model.not.found|model is not supported|invalid model selection/i.test(info)) throw new Error("probeModel");
      throw new Error("clientExit");
    }
    let answer;
    if (e === "codex") {
      const events = stdout.trim().split(/\r?\n/).filter(Boolean).map(JSON.parse);
      if (events.some((x) => x.type === "turn.completed"))
        answer = events.findLast((x) => x.type === "item.completed" && x.item?.type === "agent_message")?.item
          .text;
    } else {
      if (e === "gemini" && !result.error) answer = result.response;
      if (e === "antigravity" && !result.error && result.status === "SUCCESS") answer = result.response;
      if (e === "claude" && !result.is_error && result.type === "result" && result.subtype === "success")
        answer = result.result;
    }
    if (answer?.trim() !== challenge) throw new Error("probeResponse");
    if (route && (await read(join(route, "verified"))) !== checksum(challenge))
      throw Error("bridgeUnavailable");
    if (e === "antigravity") {
      for (const [i, file] of files.entries()) {
        if (i >= 3) await replaceState(ctx, file.path, file.before, texts[i]);
      }
    }
    checkConnection(ctx, await Promise.all(files.map((f) => readState(ctx, f.path))), model, bridge, entry, saved[0].keyHash);
    const verified = { ...entry, model, ...(bridge && { bridge }) };
    if (finishGemini) {
      const marker = join(ctx.root, "gemini-pi-binding.json");
      const oldMarker = await read(marker);
      const newMarker = JSON.stringify({ entry: verified, settings: files[0].path });
      await replace(marker, oldMarker, newMarker);
      try {
        await finishGemini(true);
      } catch (e) {
        await replace(marker, newMarker, oldMarker);
        throw e;
      }
      finishGemini = null;
    }
    if (e === "gemini") {
      await discard(ctx, saved);
    } else {
      await keepBackups(ctx, saved);
    }
    saved = null;
    if (e === "antigravity") await migrateAgyLauncher(ctx.root, entry.program);
    return verified;
  } finally {
    try {
      if (finishGemini) await finishGemini(false);
    } finally {
      try {
        if (saved) {
          await recover(ctx);
          if (saved[0].keyFields) {
            // 客户端可在失败的探针中写入无关偏好；下一候选应基于回滚后的档案重试。
            const file = files[0], current = await read(file.path);
            const baseline = parseConfig(ctx.platform, file.before), restored = parseConfig(ctx.platform, current);
            const paths = Object.keys(saved[0].keyFields).map(path => JSON.parse(path));
            if (paths.every(path => isDeepStrictEqual(at(restored, path), at(baseline, path)))) file.before = current;
          }
        }
      } finally {
        // Windows 版 agy 的辅助进程可能在主进程退出后短暂占用工作目录。
        for (let retry = 0; ; retry++) {
          try {
            await rm(temp, { recursive: true, force: true });
            break;
          } catch (error) {
            if (retry >= 20 || !["EPERM", "EBUSY", "ENOTEMPTY"].includes(error.code)) throw error;
            await delay(250);
          }
        }
      }
    }
  }
}

export async function validateLaunch(ctx, previous, keyHash) {
  const fileCredential = ctx.fileCredential || ctx.keyTemplate; // 兼容旧安装记录
  if (fileCredential && !keyHash) throw Error("configConflict");
  const current = await identify(ctx, previous.program, previous.script, undefined, previous.version, previous);
  if (
    JSON.stringify(current.hashes) !== JSON.stringify(previous.hashes) ||
    current.probeHash !== previous.probeHash ||
    JSON.stringify(current.args || []) !== JSON.stringify(previous.args || []) ||
    current.version !== previous.version
  )
    throw Error("instanceChanged");
  checkConnection(
    ctx,
    await Promise.all((await connectionPaths(ctx)).map((path) => readState(ctx, path))),
    previous.model,
    previous.bridge,
    previous,
    fileCredential ? keyHash : undefined,
  );
  if (previous.bridge) {
    const bridge = previous.bridge;
    const dir = routeDirectory(ctx.root, bridge.id);
    const config = JSON.parse(await readFile(join(dir, "route.json"), "utf8"));
    if (
      !ctx.target.connection.fallbackProtocols?.includes(bridge.protocol) ||
      !isDeepStrictEqual(config, {
        ...bridge,
        script: current.script,
        gateway: ctx.binding.baseUrl,
        model: previous.model,
      })
    )
      throw Error("configConflict");
    const hashes = await Promise.all(
      ["gemini-route.mjs", "gemini-bridge.mjs"].map((name) => digest(join(dir, name))),
    );
    if (!isDeepStrictEqual(hashes, bridge.hashes)) throw Error("instanceChanged");
  }
}

export async function removeFileKey(root, platform) {
  const historyFile = historyPath({ root, platform });
  const raw = await read(historyFile);
  const history = parseJson(raw);
  const ctx = await recoveryContext(root, platform, history);
  await recover(ctx);
  const item = history.layers?.at(-1)?.[0];
  if (!item?.keyHash) return;
  const [path] = configPaths(ctx);
  if (item.path !== path) throw Error("configConflict");
  const current = await read(path), doc = parseConfig(platform, current);
  const field = keyPath(platform), key = at(doc, field);
  if (key === undefined) return;
  if (typeof key !== "string" || checksum(key) !== item.keyHash) throw Error("configConflict");
  // 先记下主动移除，以便在两次写入之间退出后仍能重试或恢复。
  if (!item.removedKey) {
    item.removedKey = true;
    await replace(historyFile, raw, JSON.stringify(history));
  }
  setPath(doc, field, undefined);
  await replace(path, current, renderEdit(platform, current, doc));
}

export async function removeAgyKey(root) {
  const ctx = { platform: "antigravity", root };
  await recover(ctx);
  const [configPath, , markerPath] = configPaths(ctx);
  const marker = await read(markerPath);
  if (!marker) return;
  const { keyHash } = parseJson(marker);
  if (!/^[a-f0-9]{64}$/.test(keyHash)) throw Error("storage");
  const binding = parseJson(marker);
  if (binding.format === "api-key") {
    const profiles = recordedProfiles(binding.profiles);
    const file = environmentFile(root);
    const before = await readState(ctx, file);
    const [url, key] = (before || "\n").split("\n");
    const remainingKey = key && (binding.keepKey || checksum(key) !== keyHash) ? key : "";
    if (before && !remainingKey) {
      const remainingUrl = binding.keepUrl || url !== binding.url ? url : "";
      await replaceState(ctx, file, before, remainingUrl ? remainingUrl + "\n\n" : null);
    }
    for (const path of profiles) {
      const text = await read(path);
      const block = profileBlock(path, root);
      if (text?.includes(block) && !remainingKey) {
        const rest = text.replace(block, "");
        await replaceState(ctx, path, text, !rest && binding.createdProfiles?.includes(path) ? null : rest);
      }
    }
    const settingsPath = configPaths(ctx)[1], raw = await read(settingsPath);
    const settings = parseJson(raw);
    if (!remainingKey && settings.modelProvider === "gemini") {
      delete settings.modelProvider;
      await replace(settingsPath, raw, JSON.stringify(settings, null, 2) + "\n");
    }
    // 配置恢复记录可能含有上次的 Key。移除绑定时一并删除属于此安装的备份。
    const saved = await read(historyPath(ctx));
    if (saved) {
      const paths = new Set([...configPaths(ctx), ...profiles]);
      const items = JSON.parse(saved).layers.flat();
      if (!items.every(item => paths.has(item.path) && /^[a-zA-Z0-9-]+$/.test(item.id))) throw Error("storage");
      for (const item of items) await rm(item.path + "." + item.id + ".bak", {force: true});
      await replace(historyPath(ctx), saved, null);
    }
    await replace(markerPath, marker, null);
    return;
  }
  const before = await read(configPath);
  const config = parseJson(before);
  const gateway = config.gateway;
  const owned = (value) => typeof value === "string" && checksum(value) === keyHash;
  let changed = false;
  if (owned(gateway?.apiKey)) {
    delete gateway.apiKey;
    changed = true;
  }
  for (const [name, value] of Object.entries(gateway?.customHeaders || {})) {
    if (name.toLowerCase() === "x-goog-api-key" && owned(value)) {
      delete gateway.customHeaders[name];
      changed = true;
    }
  }
  if (changed) {
    if (!gateway.apiKey && !Object.keys(gateway.customHeaders || {}).length) gateway.enabled = false;
    await replace(configPath, before, JSON.stringify(config, null, 2) + "\n");
  }
  await replace(markerPath, marker, null);
}
