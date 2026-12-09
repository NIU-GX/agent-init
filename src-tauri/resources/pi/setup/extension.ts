import { Type } from "@earendil-works/pi-ai";
import { readFileSync } from "node:fs";
import { isAbsolute, join } from "node:path";
import { clientEnvironment, execute, shell } from "./setup-runtime.mjs";

function containsReply(output, challenge) {
  const contains = value => value === challenge || (value && typeof value === "object" && Object.values(value).some(contains));
  const matches = line => {
    if (line.trim() === challenge) return true;
    try { return contains(JSON.parse(line)); } catch { return false; }
  };
  return matches(output) || output.split(/\r?\n/).some(matches);
}

function commandFailure(stderr) {
  if (/\b(?:ParserError|UnexpectedToken|MissingEndCurlyBrace)\b/i.test(stderr)) return "shellSyntax";
  if (/\b(?:PathNotFound|CommandNotFoundException|ItemNotFoundException)\b/i.test(stderr)) return "notFound";
  if (/\b(?:UnauthorizedAccessException|PermissionDenied)\b/i.test(stderr)) return "permission";
  if (/\b(?:EACCES|EPERM)\b|permission denied|access is denied|拒绝访问/i.test(stderr)) return "permission";
  if (/\bENOSPC\b|no space left|磁盘空间不足/i.test(stderr)) return "diskFull";
  if (/\bENOENT\b|no such file or directory|command not found/i.test(stderr)) return "notFound";
  if (/\b(?:ETIMEDOUT|ECONNREFUSED|ENOTFOUND|ECONNRESET)\b/i.test(stderr)) return "network";
  return "unknown";
}

export default function (pi) {
  const ctx = JSON.parse(readFileSync(join(process.cwd(), "setup-context.json"), "utf8"));
  const secrets = Object.entries(process.env)
    .filter(([name, value]) => /TOKEN|API_KEY|PASSWORD|CUSTOM_HEADERS/i.test(name) && value?.length >= 5)
    .map(([, value]) => value);
  const redact = text => secrets.reduce((safe, secret) => safe.replaceAll(secret, "[已隐藏]"), text)
    .replace(/\b(?:sk-|gh[pousr]_)[A-Za-z0-9_-]{12,}/g, "[已隐藏]");
  const result = (value, details = {}) => ({content: [{type: "text", text: redact(JSON.stringify(value))}], details});
  pi.on("tool_result", event => ({content: event.content.map(part => part.type === "text" ? {...part, text: redact(part.text)} : part)}));
  const tool = (name, description, properties, execute) => pi.registerTool({name, label: name, description,
    parameters: Type.Object(properties, {additionalProperties: false}), executionMode: "sequential", execute});
  tool("run_command", "执行 Skill 指定的命令。purpose 填本次命令的主要目的。command 是 shell 命令；program 和 args 直接运行绝对路径程序。credential 为本次命令注入 TOKEN_MATRIX_API_KEY。credentialEnv 可把 task 密钥注入指定环境变量。", {
    purpose: Type.Optional(Type.Union(["discover", "checkVersion", "checkDigest", "backup", "download", "install", "configure", "probe", "recover", "restore", "remove", "launch"].map(value => Type.Literal(value)))),
    command: Type.Optional(Type.String()), program: Type.Optional(Type.String()), args: Type.Optional(Type.Array(Type.String())),
    cwd: Type.Optional(Type.String()), credential: Type.Optional(Type.Boolean()),
    env: Type.Optional(Type.Record(Type.String(),Type.String())), credentialEnv: Type.Optional(Type.Record(Type.String(),Type.Literal("task"))),
  }, async (_id, params, signal) => {
    if (Boolean(params.command) === Boolean(params.program) || (params.program && !isAbsolute(params.program))) throw Error("invalidCommand");
    if (ctx.operation === "installComponent" && (params.credential || params.credentialEnv)) throw Error("componentCredential");
    const env = {...clientEnvironment(), ...params.env};
    if (params.credential) env.TOKEN_MATRIX_API_KEY = process.env.TOKEN_MATRIX_API_KEY;
    for (const name of Object.keys(params.credentialEnv || {})) env[name] = process.env.TOKEN_MATRIX_API_KEY;
    const options = {cwd: params.cwd || process.cwd(), env, signal, timeout: 600000, measureProbe: params.purpose === "probe"};
    const out = params.program ? await execute(params.program, params.args || [], options) : await shell(params.command, options);
    const failure = out.code === 0 ? undefined : commandFailure(out.stderr);
    const proof = params.program && out.code === 0 && containsReply(out.stdout, ctx.challenge);
    return result({code: out.code, stdout: out.stdout.slice(-16000), stderr: out.stderr.slice(-4000)},
      {exitCode: out.code, ...(out.probeTiming && {probeTiming: out.probeTiming}), ...(failure ? {failure: failure === "unknown" ? commandFailure(out.stdout) : failure} : {}), ...(proof ? {probeProgram: params.program, firstArg: params.args?.[0]} : {})});
  });
  tool("setup_progress", "向桌面窗口报告当前阶段。", {phase: Type.String(), preparation: Type.Optional(Type.String())},
    async (_id, params) => result("ok", params));
  tool("setup_failure", "报告当前步骤无法继续的原因。cause 只选枚举中的错误码；无法归类时选 skillIncomplete。", {cause: Type.String({enum: ctx.failureCodes})},
    async (_id, {cause}) => ({...result("failed", {cause: ctx.failureCodes.includes(cause) ? cause : "skillIncomplete"}), terminate: true}));
}
