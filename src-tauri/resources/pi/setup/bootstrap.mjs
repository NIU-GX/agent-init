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
const tools = new Set([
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
export function rankModels(rows, platform, target) {
  if (!Array.isArray(rows) || !rows.length) throw Error("emptyModelList");
  const candidates = rows.map((r, i) => {
    if (typeof r?.id !== "string" || !r.id.trim()) throw Error("protocol");
    const alias = r.model ?? r.runtime_model ?? r.call_name;
    const list = (value) => {
      if (value == null) return null;
      if (!Array.isArray(value) || value.some((v) => typeof v !== "string")) throw Error("protocol");
      return value;
    };
    const stamp = Number(r.created);
    const created = Number.isSafeInteger(stamp) && stamp > 0 && stamp < 1e10 ? stamp :
      Number.isSafeInteger(stamp) && stamp >= 1e12 && stamp < 1e13 ? Math.floor(stamp / 1000) : null;
    return {
      candidate: i + 1,
      created,
      id: r.id,
      model: valid(alias?.trim()) ? alias.trim() : r.id.trim(),
      engines: list(r.compatible_engines ?? r.engines),
      protocols: list(r.api_protocols ?? r.supported_protocols ?? r.protocols),
      capabilities: list(r.capabilities),
    };
  });
  const usable = (c) =>
    valid(c.model) &&
    !specialized.test(c.model) &&
    (!c.capabilities?.length || c.capabilities.some((cap) => !specialized.test(cap)));
  let pool = candidates.filter(usable).map((c) => {
    const [api, source] = connection(c);
    return { ...c, api, source, version: version(c.model) };
  });
  const startup = [];
  while (pool.length && startup.length < 3) {
    let choices = pool.filter((c) => c.api);
    if (!choices.length) {
      const api = protocols.get(normalize(target.connection.protocol));
      choices = pool
        .filter(
          (c) =>
            api &&
            !c.protocols &&
            target.models?.includes(c.id) &&
            (!c.engines || c.engines.some((e) => normalize(e).replace(/-(?:cli|code)$/, "") === platform)),
        )
        .map((c) => ({ ...c, api, source: "旧 Skill 指定" }));
    }
    if (!choices.length) break;
    choices = newest(choices);
    const versions = new Map();
    for (const { version: v } of choices)
      if (v && (!versions.has(v[0]) || v[1] > versions.get(v[0]))) versions.set(...v);
    choices = newest(choices.filter((c) => !c.version || c.version[1] === versions.get(c.version[0])));
    const score = (c) =>
      Number(c.capabilities?.some((t) => tools.has(t)) || false) * 2 + Number(Boolean(c.protocols));
    const best = choices.reduce((a, b) => (score(b) > score(a) ? b : a));
    startup.push({ model: best.model, api: best.api, source: best.source });
    pool = pool.filter((c) => c.model !== best.model);
  }
  if (!startup.length) throw Error("noPiModel");
  return { candidates, startup };
}

async function bootstrap(trace) {
  const { platform, target, key } = await new Response(Bun.stdin.stream()).json();
  const response = await fetch("https://token-matrix.com/v1/models", {
    headers: { Authorization: "Bearer " + key },
    redirect: "error",
    signal: AbortSignal.timeout(15000),
  });
  trace.status = response.status;
  trace.headersMs = Date.now() - trace.started;
  if (!response.ok)
    throw Error({ 401: "invalidKey", 403: "permission", 429: "rateLimited" }[response.status] ?? "network");
  const chunks = [];
  let size = 0;
  for await (const chunk of response.body) {
    size += chunk.length;
    trace.bytes = size;
    if (size > 1024 * 1024) throw Error("protocol");
    chunks.push(chunk);
  }
  let catalog;
  try {
    catalog = JSON.parse(Buffer.concat(chunks).toString());
  } catch {
    throw Error("protocol");
  }
  const data = catalog?.data;
  return rankModels(data, platform, target);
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
      "invalidKey",
      "permission",
      "rateLimited",
    ]);
    process.stdout.write(
      JSON.stringify({ error: codes.has(error.message) ? error.message : "network", trace }),
    );
  }
}
