import piConfig from "./pi-config.json" with { type: "json" };
import { pathToFileURL } from "node:url";

const protocols = new Map([
  ...["responses", "openai-responses"].map((p) => [p, "openai-responses"]),
  ...["messages", "anthropic-messages", "anthropic", "claude", "claude-code"].map((p) => [
    p,
    "anthropic-messages",
  ]),
  ...["chat-completions", "openai-completions", "openai-chat-completions", "openai-compatible", "openai"].map(
    (p) => [p, "openai-completions"],
  ),
  ...["gemini", "google-generative-ai"].map((p) => [p, "google-generative-ai"]),
]);
const normalize = (p) => (typeof p === "string" ? p.trim().toLowerCase().replaceAll("_", "-") : "");
const valid = (p) => typeof p === "string" && /^[a-z\d][a-z\d._/:-]{0,255}$/i.test(p);
const toolCapabilities = new Set([
  "tools",
  "tool_use",
  "tool_calling",
  "function_calling",
  "tool-calling",
  "function-calling",
]);
const specialized =
  /(?:^|[-/._])(embedding|embeddings|rerank|image|imagen|tts|whisper|transcribe|audio|video|veo|realtime)(?:[-/._]|$)/i;
const engineApi = (e) =>
  ({
    gemini: "google-generative-ai",
    claude: "anthropic-messages",
    codex: "openai-responses",
    kimi: "openai-completions",
  })[normalize(e).replace(/-(?:cli|code)$/, "")];
function connection(row) {
  if (row.endpoints) {
    const api = row.endpoints.map((path) => {
      if (path === "POST /v1/responses") return "openai-responses";
      if (path === "POST /v1/chat/completions") return "openai-completions";
      if (path === "POST /v1/messages") return "anthropic-messages";
      if (/^POST \/v1beta\/models\/[^/]+:(streamGenerateContent|generateContent)$/.test(path)) return "google-generative-ai";
    }).find(Boolean);
    return [api, "服务端点"];
  }
  if (row.protocols) return [row.protocols.map((p) => protocols.get(normalize(p))).find(Boolean), "服务声明"];
  const engine = row.engines?.map(engineApi).find(Boolean);
  if (engine) return [engine, "兼容引擎"];
  const family = row.model
    .split("/")
    .pop()
    .toLowerCase()
    .match(/^(gpt-|claude-|gemini-|o[134](?:-|$))/)?.[0];
  return [
    family?.startsWith("o")
      ? "openai-responses"
      : { "gpt-": "openai-responses", "claude-": "anthropic-messages", "gemini-": "google-generative-ai" }[
          family
        ],
    "模型名称推断",
  ];
}
function version(name) {
  const match = name
    .split("/")
    .pop()
    .toLowerCase()
    .match(/^(gpt-|claude-|gemini-|o)(.+)$/);
  if (!match) return null;
  const parts = match[2].split(/[-.]/);
  const i = parts.findIndex((s) => /^\d/.test(s));
  if (i < 0 || (i !== 0 && match[1] !== "claude-") || !/^\d{1,2}o?$/.test(parts[i])) return null;
  const numbers = [parseInt(parts[i]), 0, 0];
  for (let j = 1; j <= 2 && /^\d{1,2}$/.test(parts[i + j]); j++) numbers[j] = Number(parts[i + j]);
  const date = name.match(/(20\d\d)-?(\d\d)-?(\d\d)$/);
  return [
    match[1],
    numbers.map((n) => String(n).padStart(2, "0")).join("") + (date ? date.slice(1).join("") : "00000000"),
  ];
}
function newest(candidates) {
  if (!candidates.length || candidates.some((c) => !c.created)) return candidates;
  const best = Math.max(...candidates.map((c) => c.created));
  return candidates.filter((c) => c.created === best);
}
function parseModels(rows) {
  if (!Array.isArray(rows)) throw Error("protocol");
  if (!rows.length) throw Error("emptyModelList");
  return rows.map((r) => {
    if (typeof r?.id !== "string" || !r.id.trim()) throw Error("protocol");
    const alias = r.model ?? r.runtime_model ?? r.call_name;
    const list = (value) => {
      if (value == null) return null;
      if (!Array.isArray(value) || value.some((v) => typeof v !== "string")) throw Error("protocol");
      return value;
    };
    const stamp = r.created == null ? Date.parse(r.created_at) : Number(r.created);
    const created = Number.isSafeInteger(stamp) && stamp > 0 && stamp < 1e10 ? stamp :
      Number.isSafeInteger(stamp) && stamp >= 1e12 && stamp < 1e13 ? Math.floor(stamp / 1000) : null;
    return {
      created,
      id: r.id,
      family: normalize(r.family),
      familyName: typeof r.family_name === "string" ? r.family_name.trim() : "",
      tools: list(r.tools) ?? [],
      endpoints: list(r.endpoints),
      model: typeof alias === "string" && valid(alias.trim()) ? alias.trim() : r.id.trim(),
      engines: list(r.compatible_engines ?? r.engines),
      protocols: list(r.api_protocols ?? r.supported_protocols ?? r.protocols),
      capabilities: list(r.capabilities),
    };
  });
}

const basename = (model) => model.split("/").pop().toLowerCase();
const isGpt = (model) => /^gpt-.+/.test(basename(model));
const usable = (c) =>
  valid(c.model) && !specialized.test(c.model) &&
  (!c.capabilities?.length || c.capabilities.some((cap) => !specialized.test(cap)));

// 每个家族只生成一张卡片，保留其文本模型支持的工具供 Skill 匹配。
function modelFamilies(models) {
  const families = new Map();
  for (const row of models) {
    if (!row.family || !usable(row)) continue;
    if (!families.has(row.family)) {
      families.set(row.family, { family: row.family, familyName: "", tools: new Set() });
    }
    const group = families.get(row.family);
    group.familyName ||= row.familyName;
    for (const raw of row.tools) {
      const tool = raw.trim().toLowerCase();
      if (tool) group.tools.add(tool);
    }
  }
  return [...families.values()].map(({ family, familyName, tools }) => ({
    family, familyName: familyName || family, tools: [...tools],
  }));
}

export function discoverPlatforms(rows) {
  return modelFamilies(parseModels(rows));
}

export function rankModels(rows, tool, family, configuredModel = piConfig.model) {
  const models = parseModels(rows);
  const group = modelFamilies(models).find((g) => g.family === family);
  if (!group || !tool) throw Error("noClientModel");
  const candidates = models.filter((c) => usable(c) && c.family === family &&
      c.tools.some((t) => t.trim().toLowerCase() === tool.toLowerCase()))
    .map((c, i) => ({ ...c, candidate: i + 1 }));
  if (!candidates.length) throw Error("noClientModel");
  let pool = models.filter((c) => usable(c) && c.family === "gpt" && isGpt(c.model)).map((c) => {
    const [api, source] = connection(c);
    return { ...c, api, source, version: version(c.model) };
  });
  const selected = configuredModel.trim();
  pool = pool.filter((c) => c.api);
  const startup = [];
  while (pool.length && startup.length < 3) {
    const preferred = pool.filter((c) => c.model === selected || c.id === selected);
    let choices = newest(preferred.length ? preferred : pool);
    const versions = new Map();
    for (const { version: v } of choices)
      if (v && (!versions.has(v[0]) || v[1] > versions.get(v[0]))) versions.set(...v);
    choices = newest(choices.filter((c) => !c.version || c.version[1] === versions.get(c.version[0])));
    const score = (c) =>
      Number(c.capabilities?.some((t) => toolCapabilities.has(t)) || false) * 2 + Number(Boolean(c.protocols));
    const best = choices.reduce((a, b) => (score(b) > score(a) ? b : a));
    startup.push({ model: best.model, api: best.api, source: best.source });
    pool = pool.filter((c) => c.model !== best.model);
  }
  if (!startup.length) throw Error("noPiModel");
  return { candidates, startup, group };
}

export function catalogError(status, body = "") {
  if (status === 402 || status === 400 && /额度(?:已用完|不足|已耗尽)|余额不足|insufficient_quota/i.test(body))
    return "probeQuota";
  return { 401: "invalidKey", 403: "permission", 429: "rateLimited" }[status] ?? "network";
}

async function bootstrap(trace) {
  const { tool, family, key } = await new Response(Bun.stdin.stream()).json();
  const response = await fetch("https://token-matrix.com/v1/models", {
    headers: { Authorization: "Bearer " + key },
    redirect: "error",
    signal: AbortSignal.timeout(15000),
  });
  trace.status = response.status;
  trace.headersMs = Date.now() - trace.started;
  if (!response.ok && response.status !== 400) throw Error(catalogError(response.status));
  const chunks = [];
  let size = 0;
  for await (const chunk of response.body) {
    size += chunk.length;
    trace.bytes = size;
    if (!response.ok && size > 8192) throw Error("network");
    if (size > 1024 * 1024) throw Error("protocol");
    chunks.push(chunk);
  }
  const body = Buffer.concat(chunks).toString();
  if (!response.ok) throw Error(catalogError(response.status, body));
  let catalog;
  try {
    catalog = JSON.parse(body);
  } catch {
    throw Error("protocol");
  }
  const data = catalog?.data;
  return family ? rankModels(data, tool, family) : { platforms: discoverPlatforms(data) };
}
if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  const trace = { started: Date.now(), bytes: 0 };
  try {
    process.stdout.write(JSON.stringify({ ...(await bootstrap(trace)), trace }));
  } catch (error) {
    const codes = new Set([
      "protocol",
      "emptyModelList",
      "noPiModel",
      "noClientModel",
      "invalidKey",
      "probeQuota",
      "permission",
      "rateLimited",
    ]);
    process.stdout.write(
      JSON.stringify({ error: codes.has(error.message) ? error.message : "network", trace }),
    );
  }
}
