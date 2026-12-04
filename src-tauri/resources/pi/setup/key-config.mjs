import { isDeepStrictEqual as equal } from "node:util";

const slot = "<YOUR_API_KEY>";
const object = (v) => v != null && typeof v === "object" && !Array.isArray(v) && !(v instanceof Date);
const providerKeys = ["auth", "env_key", "env_http_headers", "aws"];
const claudeOverrides = /^(ANTHROPIC_(API_KEY|CUSTOM_HEADERS|MODEL|DEFAULT_.*MODEL.*)|CLAUDE_CODE_(OAUTH_TOKEN|USE_BEDROCK|USE_VERTEX|USE_FOUNDRY|SUBAGENT_MODEL))$/;
export const fileKeyPlatform = (platform) => platform === "codex" || platform === "claude";
export const keyPath = (platform) => platform === "codex"
  ? ["model_providers", "OpenAI", "experimental_bearer_token"] : ["env", "ANTHROPIC_AUTH_TOKEN"];

export function parseConfig(platform, text) {
  const raw = (text || "").replace(/^\uFEFF/, "");
  const doc = platform === "codex" ? Bun.TOML.parse(raw) : JSON.parse(raw || "{}");
  if (!object(doc)) throw Error("profileWrite");
  return doc;
}

export function keyTemplate(ctx, model) {
  const gateway = ctx.binding.baseUrl.replace(/\/+$/, "").replace(/\/v1$/, "");
  if (ctx.platform === "claude") {
    return {
      $schema: "https://json.schemastore.org/claude-code-settings.json",
      model,
      env: { ANTHROPIC_BASE_URL: gateway, ANTHROPIC_AUTH_TOKEN: slot, CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC: "1" },
    };
  }
  return {
    model_provider: "OpenAI", model, review_model: model, web_search: "live",
    disable_response_storage: true, network_access: "enabled",
    ...(process.platform === "win32" && { windows_wsl_setup_acknowledged: true }),
    model_providers: {
      OpenAI: {
        name: "OpenAI", base_url: gateway + "/v1", model_catalog_url: gateway + "/v1/models",
        wire_api: "responses", requires_openai_auth: false, experimental_bearer_token: slot,
        http_headers: { "x-openai-actor-authorization": "local-image-extension" },
      },
    },
    features: { api_key_model_discovery: true, image_generation: true, goals: true },
  };
}

export function encodeConfig(platform, doc) {
  return platform === "codex" ? Bun.TOML.stringify(doc) : JSON.stringify(doc, null, 2) + "\n";
}

function section(doc, key) {
  if (!Object.hasOwn(doc, key)) doc[key] = {};
  if (!object(doc[key])) throw Error("configConflict");
  return doc[key];
}

export function bindKey(ctx, before, draft, model, key) {
  const { platform } = ctx;
  if (!key) throw Error("storage");
  const template = keyTemplate(ctx, model);
  const input = parseConfig(platform, draft);
  if (!equal(input, template) && !equal(input, keyTemplate(ctx, ctx.binding.model))) throw Error("configConflict");
  const doc = parseConfig(platform, before);
  if (platform === "codex") {
    const { model_providers, features, ...top } = template;
    Object.assign(doc, top);
    const provider = section(section(doc, "model_providers"), "OpenAI");
    for (const name of providerKeys) delete provider[name];
    Object.assign(provider, model_providers.OpenAI, { experimental_bearer_token: key });
    Object.assign(section(doc, "features"), features);
  } else {
    const env = section(doc, "env");
    for (const name of Object.keys(env)) if (claudeOverrides.test(name)) delete env[name];
    delete doc.apiKeyHelper;
    doc.$schema = template.$schema;
    doc.model = model;
    Object.assign(env, template.env, { ANTHROPIC_AUTH_TOKEN: key });
  }
  return renderEdit(platform, before, doc);
}

export function matchesKeyConfig(ctx, doc, model, keyHash, hash) {
  const { platform } = ctx;
  const key = at(doc, keyPath(platform));
  if (typeof key !== "string" || !key || hash(key) !== keyHash) return false;
  const template = keyTemplate(ctx, model);
  const matches = (value, expected) => object(expected)
    ? object(value) && Object.entries(expected).every(([k, v]) => matches(value[k], v))
    : value === (expected === slot ? key : expected);
  if (!matches(doc, template)) return false;
  if (platform === "claude") return !doc.apiKeyHelper && !Object.keys(doc.env).some(k => claudeOverrides.test(k));
  const provider = doc.model_providers.OpenAI;
  return !providerKeys.some(k => Object.hasOwn(provider, k)) &&
    equal(provider.http_headers, template.model_providers.OpenAI.http_headers);
}

export const at = (doc, path) => path.reduce((v, k) => v && Object.hasOwn(v, k) ? v[k] : undefined, doc);

// 只记录实际改变的叶字段。恢复时同一 env 或 features 中的新设置也可保留。
export function changedPaths(before, after, prefix = []) {
  if (equal(before, after)) return [];
  if ((object(before) || before === undefined) && (object(after) || after === undefined)) {
    const keys = new Set([...Object.keys(before || {}), ...Object.keys(after || {})]);
    if (keys.size) return [...keys].flatMap(k =>
      changedPaths(at(before, [k]), at(after, [k]), [...prefix, k]));
  }
  return [prefix];
}

export function setPath(doc, path, value, baseline) {
  const [k, ...rest] = path;
  if (!k || ["__proto__", "constructor", "prototype"].includes(k)) throw Error("configConflict");
  if (rest.length) {
    const child = section(doc, k);
    setPath(child, rest, value, baseline?.[k]);
    if (!Object.keys(child).length && baseline?.[k] === undefined) delete doc[k];
  } else if (value === undefined) delete doc[k];
  else doc[k] = value;
}

// 常规 TOML 表保留无关行与注释。内联表、带引号的表或多行值以解析后的等价性兜底。
export function renderEdit(platform, before, doc) {
  const original = parseConfig(platform, before);
  if (equal(original, doc)) return before;
  if (platform !== "codex" || !before) return encodeConfig(platform, doc);
  const changes = changedPaths(original, doc);
  const sections = new Map();
  for (const path of changes) {
    const table = path.slice(0, -1).join(".");
    if (!sections.has(table)) sections.set(table, new Map());
    sections.get(table).set(path.at(-1), at(doc, path));
  }
  const lines = [], newline = before.includes("\r\n") ? "\r\n" : "\n";
  let table = "";
  function flush() {
    const fields = sections.get(table);
    if (!fields) return;
    for (const [name, value] of fields) {
      if (value !== undefined) lines.push(Bun.TOML.stringify({ [name]: value }).trimEnd());
    }
    sections.delete(table);
  }
  const sourceLines = before.split(/\r?\n/);
  if (sourceLines.at(-1) === "") sourceLines.pop();
  for (const line of sourceLines) {
    const header = line.match(/^\s*\[([^\]]+)\]\s*(?:#.*)?$/);
    if (header) { flush(); table = header[1]; }
    const name = line.match(/^\s*([\w-]+)\s*=/)?.[1];
    if (!name || !sections.get(table)?.has(name)) lines.push(line);
  }
  flush();
  for (const name of [...sections.keys()]) {
    table = name;
    if ([...sections.get(name).values()].some(v => v !== undefined)) lines.push("[" + name + "]");
    flush();
  }
  const candidate = lines.join(newline) + newline;
  try { if (equal(parseConfig(platform, candidate), doc)) return candidate; } catch {}
  return encodeConfig(platform, doc);
}
