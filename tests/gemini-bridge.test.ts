import { test } from "node:test";
import assert from "node:assert/strict";
import { upstreamRequest } from "../src-tauri/resources/pi/setup/gemini-bridge.mjs";

const turn = {
  systemInstruction: { parts: [{ text: "system message" }] },
  tools: [{ functionDeclarations: [{ name: "get_size", parameters: { type: "OBJECT", properties: { TYPE: { type: "STRING" } } } }] }],
  contents: [
    { role: "user", parts: [{ text: "question" }] },
    { role: "model", parts: [{ functionCall: { name: "get_size", args: { TYPE: "file" } } }] },
    { role: "user", parts: [{ functionResponse: { name: "get_size", response: { size: 4 } } }] },
  ],
};

test("Gemini 的工具与对应结果可通过两个备用协议传递", () => {
  const chat = upstreamRequest(turn, "authorized", false);
  assert.equal(chat.messages[0].content, "system message");
  assert.equal(chat.tools[0].function.parameters.properties.TYPE.type, "string");
  const call = chat.messages[2].tool_calls[0];
  assert.equal(chat.messages[3].tool_call_id, call.id);
  assert.equal(JSON.parse(call.function.arguments).TYPE, "file");
  const responses = upstreamRequest(turn, "authorized", true);
  assert.equal(responses.instructions, "system message");
  assert.equal(responses.input[1].type, "function_call");
  assert.equal(responses.input[2].call_id, responses.input[1].call_id);
  assert.deepEqual(JSON.parse(responses.input[2].output), { size: 4 });
});

test("无法对应的工具结果会终止转换", () => {
  assert.throws(() => upstreamRequest({ contents: [turn.contents[2]] }, "authorized", false), /unmatchedToolResult/);
});
