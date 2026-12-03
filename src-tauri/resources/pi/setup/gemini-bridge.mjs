import { createServer } from "node:http";
import { createHmac } from "node:crypto";

// Gemini 的 type 枚举使用大写；属性名须保留原样。
function schema(value) {
  if (Array.isArray(value)) return value.map(schema);
  if (!value || typeof value !== "object") return value;
  const out = { ...value };
  if (typeof out.type === "string") out.type = out.type.toLowerCase();
  if (out.properties)
    out.properties = Object.fromEntries(Object.entries(out.properties).map(([k, v]) => [k, schema(v)]));
  for (const key of ["items", "anyOf", "allOf", "oneOf"]) if (out[key]) out[key] = schema(out[key]);
  return out;
}

export function upstreamRequest(input, model, responses) {
  const messages = [];
  const pending = [];
  const system = input.systemInstruction?.parts?.map((p) => p.text).join("\n");
  if (system && !responses) messages.push({ role: "system", content: system });
  for (const turn of input.contents ?? []) {
    const role = turn.role === "model" ? "assistant" : "user";
    const parts = [];
    const calls = [];
    for (const part of turn.parts ?? []) {
      if (part.thought) continue;
      if (typeof part.text === "string") {
        parts.push({ type: "text", text: part.text });
      } else if (part.inlineData?.mimeType?.startsWith("image/")) {
        parts.push({
          type: "image_url",
          image_url: { url: `data:${part.inlineData.mimeType};base64,${part.inlineData.data}` },
        });
      } else if (part.functionCall) {
        const { name, args, id } = part.functionCall;
        const callId = id || `call_${messages.length}_${calls.length}`;
        calls.push({
          id: callId,
          type: "function",
          function: { name, arguments: JSON.stringify(args ?? {}) },
        });
        pending.push({ id: callId, name });
      } else if (part.functionResponse) {
        const result = part.functionResponse;
        const index = pending.findIndex((call) =>
          result.id ? call.id === result.id : call.name === result.name,
        );
        if (index < 0) throw new Error("unmatchedToolResult");
        const [call] = pending.splice(index, 1);
        messages.push({ role: "tool", tool_call_id: call.id, content: JSON.stringify(result.response) });
      } else {
        throw new Error("unsupportedContent");
      }
    }
    if (parts.length || calls.length) {
      const message = {
        role,
        content: parts.every((p) => p.type === "text") ? parts.map((p) => p.text).join("") : parts,
      };
      if (calls.length) message.tool_calls = calls;
      messages.push(message);
    }
  }
  const declarations = (input.tools ?? [])
    .flatMap((tool) => tool.functionDeclarations ?? [])
    .map((fn) => ({
      name: fn.name,
      description: fn.description,
      parameters: schema(fn.parametersJsonSchema ?? fn.parameters ?? { type: "object", properties: {} }),
    }));
  const body = { model, stream: true };
  if (responses) {
    body.store = false;
    body.instructions = system ?? "";
    body.input = messages.flatMap((m) => {
      if (m.role === "tool")
        return [{ type: "function_call_output", call_id: m.tool_call_id, output: m.content }];
      const items = [];
      if (m.content)
        items.push({
          role: m.role,
          content: Array.isArray(m.content)
            ? m.content.map((p) =>
                p.type === "text"
                  ? { type: "input_text", text: p.text }
                  : { type: "input_image", image_url: p.image_url.url },
              )
            : m.content,
        });
      for (const call of m.tool_calls ?? [])
        items.push({ type: "function_call", call_id: call.id, ...call.function });
      return items;
    });
    if (declarations.length) body.tools = declarations.map((fn) => ({ type: "function", ...fn }));
  } else {
    body.messages = messages;
    if (declarations.length) body.tools = declarations.map((fn) => ({ type: "function", function: fn }));
  }
  if (input.generationConfig?.responseMimeType === "application/json") {
    const format = input.generationConfig.responseJsonSchema ?? input.generationConfig.responseSchema;
    const descriptor = format
      ? { type: "json_schema", name: "result", schema: schema(format) }
      : { type: "json_object" };
    if (responses) body.text = { format: descriptor };
    else
      body.response_format = format
        ? { type: "json_schema", json_schema: { name: "result", schema: descriptor.schema } }
        : descriptor;
  }
  return body;
}

function toolPart(id, name, args) {
  return { functionCall: { id, name, args: JSON.parse(args || "{}") } };
}

function responseParts(response) {
  if (response.error || response.status === "failed") throw new Error("upstreamFailure");
  return (response.output ?? []).flatMap((item) =>
    item.type === "function_call"
      ? [toolPart(item.call_id, item.name, item.arguments)]
      : (item.content ?? []).filter((p) => p.type === "output_text").map((p) => ({ text: p.text })),
  );
}

async function* upstreamEvents(body) {
  const decoder = new TextDecoder();
  let buffer = "";
  for await (const chunk of body) {
    buffer += decoder.decode(chunk, { stream: true });
    let end;
    while ((end = buffer.indexOf("\n")) !== -1) {
      const line = buffer.slice(0, end).trimEnd();
      buffer = buffer.slice(end + 1);
      if (!line.startsWith("data:")) continue;
      const data = line.slice(5).trim();
      if (data === "[DONE]") return;
      yield JSON.parse(data);
    }
    if (buffer.length > 8 * 1024 * 1024) throw new Error("oversizedEvent");
  }
}

async function readReply(response, responses) {
  if (!response.headers.get("content-type")?.includes("text/event-stream")) {
    const value = await response.json();
    if (responses) return responseParts(value);
    const msg = value.choices?.[0]?.message;
    if (!msg) throw new Error("invalidReply");
    return [
      ...(msg.content ? [{ text: msg.content }] : []),
      ...(msg.tool_calls ?? []).map((c) => toolPart(c.id, c.function.name, c.function.arguments)),
    ];
  }
  let text = "";
  let finished = false;
  const calls = new Map();
  for await (const event of upstreamEvents(response.body)) {
    if (event.error || event.type === "response.failed") throw new Error("upstreamFailure");
    if (responses) {
      if (event.type === "response.completed") return responseParts(event.response);
      continue;
    }
    const choice = event.choices?.[0];
    if (choice?.finish_reason) finished = true;
    text += choice?.delta?.content ?? "";
    for (const part of choice?.delta?.tool_calls ?? []) {
      const call = calls.get(part.index) ?? { id: "", name: "", arguments: "" };
      call.id ||= part.id;
      call.name += part.function?.name ?? "";
      call.arguments += part.function?.arguments ?? "";
      calls.set(part.index, call);
    }
  }
  if (!finished) throw new Error("incompleteReply");
  return [
    ...(text ? [{ text }] : []),
    ...Array.from(calls.values(), (c) => toolPart(c.id, c.name, c.arguments)),
  ];
}

// 单个本机协议适配器。每次请求由 Gemini 凭据库确认绑定仍有效。
export function bridgeServer(binding, credentials, observe) {
  const { protocol, gateway, model } = binding;
  if (!["openai-responses", "openai-completions"].includes(protocol)) throw Error("unsupportedProtocol");
  const responses = protocol === "openai-responses";
  const route = new URL(responses ? "/v1/responses" : "/v1/chat/completions", gateway);
  const server = createServer(async (req, res) => {
    const fail = (code, message) => {
      res.writeHead(code, { "Content-Type": "application/json" });
      res.end(JSON.stringify({ error: { code, message } }));
    };
    let secrets;
    try {
      secrets = await credentials();
    } catch {
      return fail(403, "bindingRemoved");
    }
    const { localKey, key } = secrets;
    if (req.method === "GET" && /^\/ready\/[a-f0-9-]{36}$/.test(req.url)) {
      res.end(createHmac("sha256", localKey).update(req.url).digest("hex"));
      return;
    }
    if (req.method !== "POST" || req.headers["x-goog-api-key"] !== localKey) return fail(403, "forbidden");
    const path = req.url.split("?")[0];
    if (!/^\/v1(?:beta)?\/models\/.+:(streamGenerateContent|generateContent)$/.test(path))
      return fail(404, "unsupportedMethod");
    const cancel = new AbortController();
    res.on("close", () => cancel.abort());
    try {
      const chunks = [];
      let size = 0;
      for await (const chunk of req) {
        size += chunk.length;
        if (size > 32 * 1024 * 1024) return fail(413, "requestTooLarge");
        chunks.push(chunk);
      }
      const body = upstreamRequest(JSON.parse(Buffer.concat(chunks).toString("utf8")), model, responses);
      const upstream = await fetch(route, {
        method: "POST",
        redirect: "error",
        headers: { Authorization: "Bearer " + key, "Content-Type": "application/json" },
        body: JSON.stringify(body),
        signal: AbortSignal.any([cancel.signal, AbortSignal.timeout(180_000)]),
      });
      if (!upstream.ok) {
        await upstream.body?.cancel();
        return fail(upstream.status, "upstream HTTP " + upstream.status);
      }
      const parts = await readReply(upstream, responses);
      await observe(parts);
      if (!parts.length) return fail(502, "emptyReply");
      const result = JSON.stringify({
        candidates: [{ index: 0, finishReason: "STOP", content: { role: "model", parts } }],
      });
      const stream = path.endsWith(":streamGenerateContent");
      res.writeHead(200, { "Content-Type": stream ? "text/event-stream" : "application/json" });
      res.end(stream ? "data: " + result + "\n\n" : result);
    } catch {
      if (!res.destroyed) fail(502, "protocolAdapterFailure");
    }
  });
  return server;
}
