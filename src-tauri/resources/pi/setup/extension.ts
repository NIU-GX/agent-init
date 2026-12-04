import { Type } from "@earendil-works/pi-ai";
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { drafts, prepareGemini, verifyClient } from "./connection.mjs";
import { locateAgy } from "./identity.mjs";
import { fetchArtifact, shell } from "./setup-runtime.mjs";

export default function (pi) {
  const ctx = JSON.parse(readFileSync(join(process.cwd(), "setup-context.json"), "utf8"));
  const workspace = process.cwd();
  const agy = ctx.platform === "antigravity" && ctx.target.product === "antigravity-cli";
  let stage;
  const secrets = Object.entries(process.env)
    .filter(([name, value]) => /(?:TOKEN|API_KEY|PASSWORD|CUSTOM_HEADERS)/i.test(name) && value?.length >= 5)
    .map(([, value]) => value);
  const redact = (text) =>
    secrets
      .reduce((safe, secret) => safe.replaceAll(secret, "[已隐藏]"), text)
      .replace(/\b(?:sk-|gh[pousr]_)[A-Za-z0-9_-]{12,}/g, "[已隐藏]");
  const result = (value, details = {}) => ({
    content: [{ type: "text", text: redact(JSON.stringify(value)) }],
    details,
  });
  pi.on("tool_result", (event) => ({
    content: event.content.map((part) =>
      part.type === "text" ? { ...part, text: redact(part.text) } : part,
    ),
  }));
  const tool = (name, description, properties, execute) =>
    pi.registerTool({
      name,
      label: name,
      description,
      parameters: Type.Object(properties, { additionalProperties: false }),
      executionMode: "sequential",
      execute,
    });
  tool(
    "run_command",
    "以当前用户执行安装 Skill 需要的命令。Windows 为 PowerShell，macOS/Linux 为 sh。返回退出码和输出。",
    {
      command: Type.String(),
      cwd: Type.Optional(Type.String()),
    },
    async (_id, { command, cwd }, signal) => {
      const { code, stdout, stderr } = await shell(command, {
        cwd: cwd || workspace,
        signal,
        timeout: 600000,
      });
      return result({ code, stdout: stdout.slice(-16000), stderr: stderr.slice(-4000) });
    },
  );
  tool(
    "fetch_artifact",
    "取得并校验任务清单中的制品，返回本机文件路径。默认客户端；运行时传其 id。",
    {
      runtime: Type.Optional(Type.String()),
    },
    async (_id, { runtime }, signal, update) => {
      const record = runtime
        ? ctx.target.runtimes.find((r) => r.id === runtime)?.artifact
        : ctx.target.artifact;
      const file = await fetchArtifact(record, join(ctx.root, "artifacts"), signal, (downloaded, total) =>
        update?.(result("正在下载", { downloaded, total })),
      );
      return result({ file, install: record.install });
    },
  );
  tool(
    "connection_files",
    "取得本次连接的用户配置草稿路径。用文件工具编辑草稿，verify_client 将在验收时合并生效。",
    {},
    async () => {
      stage ??= await drafts(ctx, workspace);
      return result(stage.info);
    },
  );
  tool(
    "setup_progress",
    "向桌面窗口报告实际正在执行的阶段和安装方式。",
    {
      phase: Type.Union(
        ["detect", "download", "install", "upgrade", "configure", "verify"].map((v) => Type.Literal(v)),
      ),
      preparation: Type.Optional(Type.Union(["install", "upgrade", "reuse"].map((v) => Type.Literal(v)))),
    },
    async (_id, params) => result("ok", params),
  );
  tool(
    "setup_failure",
    "检查或修复后已确认无法继续，向桌面端提交具体原因。",
    {
      cause: Type.Union(
        [
          "unknownSource",
          "discoveryFailed",
          ...((agy || ctx.target.product === "claude-code") && ctx.target.kind === "cli" ? [] : ["versionTooNew"]),
          "updateUnavailable",
          "updaterBlocked",
          "updatePermission",
          "updateBusy",
          "updateRestart",
          "diskFull",
          "artifactWrite",
          "digestMismatch",
          "network",
          "archive",
          "versionMismatch",
          "configConflict",
          "profileWrite",
          "terminalEntry",
          "geminiKeyGroup",
          "geminiRecoveryFailed",
          "probeAuth",
          "probeModel",
          "probeResponse",
          "desktopAdapterMissing",
        ].map((value) => Type.Literal(value)),
      ),
    },
    async (_id, { cause }) => ({ ...result({ cause }, { cause }), terminate: true }),
  );
  async function verificationResult(action) {
    try {
      const entry = await action();
      if (!entry)
        return result({
          status: "inspectRequired",
          message: "未识别普通入口。按 Skill 检查安装来源或完成安装后带绝对路径再次调用。",
        });
      return { ...result({ status: "ready" }, { verified: entry }), terminate: true };
    } catch (error) {
      const cause = /^[A-Za-z][A-Za-z0-9]{1,40}$/.test(error.message) ? error.message : "probeResponse";
      return result(
        {
          status: "failed",
          cause,
          ...(cause === "clientVersionRequired" && { message: "请将实际 claude --version 的三段数字作为 version 再次调用 verify_client。" }),
          ...(cause === "geminiRecoveryFailed" && {
            message:
              "已尝试清单中的连接协议。若有尚未尝试的兼容候选，可带 candidate 调用 prepare_gemini 再验证。",
          }),
        },
        { cause },
      );
    }
  }
  if (ctx.platform === "gemini" && ctx.target.kind === "cli") {
    tool(
      "prepare_gemini",
      "优先复用本机 Gemini CLI，一次完成查找、连接草稿和真实验证，包括协议自动恢复。首次直接空参数调用；复杂入口也可提交已确认的 program 和 script。",
      {
        program: Type.Optional(Type.String()),
        script: Type.Optional(Type.String()),
        candidate: Type.Optional(Type.Integer({ minimum: 1 })),
      },
      async (_id, params, signal, update) => {
        return verificationResult(
          () =>
            prepareGemini(ctx, workspace, params, signal, (details) =>
              update?.(result("准备 Gemini", details)),
            ),
        );
      },
    );
  }
  tool(
    "verify_client",
    "通过实际客户端验收配置。Codex Desktop 提供桌面启动程序绝对路径，在 Linux 提供 flatpak 路径，适配器会验证同一桌面发行包中的运行时。Antigravity CLI 首次空参数调用，自动查找 agy 并按官方制品核实自动更新，也可提供原生路径。Node 客户端传实际 node 和 npm 包声明的 script 入口。更换客户端模型时传候选编号。",
    {
      program: agy ? Type.Optional(Type.String()) : Type.String(),
      version: Type.Optional(Type.String({ description: "Claude Code 原生入口实际版本，例如 2.1.334，用于核对对应版本的官方制品。" })),
      script: Type.Optional(Type.String()),
      candidate: Type.Optional(Type.Integer({ minimum: 1 })),
    },
    async (_id, params, signal, update) => verificationResult(async () => {
      if (agy) {
        const program = params.program ?? await locateAgy(process.env.PATH || "",
          join(ctx.root, "pi-clients", "antigravity", ctx.target.version));
        if (!program) return null;
        if (!params.program) update?.(result("检查已有 agy", { phase: "detect", preparation: "reuse" }));
        params = { ...params, program };
        stage ??= await drafts(ctx, workspace);
      }
      return verifyClient(ctx, stage, params, signal, (details) => update?.(result("验证客户端连接", details)));
    }),
  );
}
