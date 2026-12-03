import { createHash, createHmac, randomUUID } from "node:crypto";
import { tmpdir } from "node:os";
import { spawn } from "node:child_process";
import { readdir, readFile, writeFile, unlink } from "node:fs/promises";
import { dirname, join } from "node:path";
import { pathToFileURL } from "node:url";
import { setTimeout as delay } from "node:timers/promises";
import { bridgeServer } from "./gemini-bridge.mjs";

const dir = dirname(process.argv[1]);
const profile = join(dir, "route.json");
async function run() {
  const config = JSON.parse(await readFile(profile, "utf8"));
  const { port } = config;
  const script = process.argv[2];
  if (
    script !== config.script &&
    !(process.platform === "win32" && script?.replaceAll("\\", "/") === config.script.replaceAll("\\", "/"))
  )
    throw Error("instanceChanged");
  const core = (await readdir(dirname(script))).sort().find((name) => /^core-[A-Z0-9]+\.js$/.test(name));
  if (!core) throw Error("nativeCredentialUnavailable");
  const { KeychainService } = await import(pathToFileURL(join(dirname(script), core)).href);
  const vault = new KeychainService("gemini-cli-api-key");
  async function credentials() {
    const record = JSON.parse((await vault.getPassword("token-matrix-previous")) || "null");
    if (
      !record?.bridge ||
      ["id", "gateway", "protocol", "model", "port", "script"].some(
        (field) => record.bridge[field] !== config[field],
      )
    )
      throw Error("bindingRemoved");
    return record.bridge;
  }
  if (process.argv[3] === "serve") {
    const server = bridgeServer(config, credentials, async (parts) => {
      const expected = await readFile(join(dir, "challenge"), "utf8").catch(() => null);
      if (
        expected &&
        parts.some((p) => p.text && createHash("sha256").update(p.text.trim()).digest("hex") === expected)
      ) {
        await writeFile(join(dir, "verified"), expected, { mode: 0o600 });
        await unlink(join(dir, "challenge"));
      }
    });
    let active = 0;
    const idle = setTimeout(() => server.close(), 120000);
    server.on("request", (_req, res) => {
      active++;
      idle.refresh();
      res.once("close", () => {
        active--;
        idle.refresh();
      });
    });
    // 活跃的流式请求可超过空闲期。凭据移除后不再受理新的请求。
    const watch = setInterval(async () => {
      try {
        await readFile(profile);
        if (active) idle.refresh();
      } catch {
        server.close();
        server.closeAllConnections();
      }
    }, 500);
    server.on("close", () => {
      clearInterval(watch);
      clearTimeout(idle);
    });
    await new Promise((ok, fail) => server.once("error", fail).listen(port, "127.0.0.1", ok));
    return;
  }
  // BeforeModel 在普通 gemini 入口和探针中使用相同配置。健康检查不发送任何凭据。
  const { localKey } = await credentials();
  const path = "/ready/" + randomUUID();
  const expected = createHmac("sha256", localKey).update(path).digest("hex");
  async function ready() {
    try {
      const resp = await fetch("http://127.0.0.1:" + port + path, {
        signal: AbortSignal.timeout(500),
        redirect: "error",
      });
      if ((await resp.text()) !== expected) throw Error("occupied");
      return true;
    } catch (e) {
      if (e.message === "occupied") throw e;
      return false;
    }
  }
  if (!(await ready())) {
    // Windows PowerShell 5 的钩子管道会等继承句柄的后代退出。用 ShellExecute 启动独立的隐藏进程。
    const args = [process.argv[1], script, "serve"];
    let launcher = process.execPath;
    let launchArgs = args;
    if (process.platform === "win32") {
      const literal = (value) => "'" + value.replaceAll("'", "''") + "'";
      const quoted = args.map((value) => '"' + value + '"').join(" ");
      launcher = join(process.env.SystemRoot, "System32/WindowsPowerShell/v1.0/powershell.exe");
      const startCommand =
        "$ErrorActionPreference='Stop'; Start-Process -WindowStyle Hidden -FilePath " +
        literal(process.execPath) +
        " -ArgumentList " +
        literal(quoted);
      launchArgs = [
        "-NoProfile",
        "-NonInteractive",
        "-EncodedCommand",
        Buffer.from(startCommand, "utf16le").toString("base64"),
      ];
    }
    const child = spawn(launcher, launchArgs, {
      stdio: "ignore",
      detached: process.platform !== "win32",
      windowsHide: true,
      cwd: tmpdir(),
    });
    child.on("error", () => {});
    child.unref();
    let running = false;
    for (let i = 0; i < 50; i++) {
      await delay(100);
      if (await ready()) {
        running = true;
        break;
      }
    }
    if (!running) throw Error("bridgeUnavailable");
  }
  process.stdout.write("{}");
}
try {
  await run();
} catch {
  if (process.argv[3] === "serve") process.exit(1);
  // 让 Gemini 明确停止本轮，避免将会话内容发送到未核实的本机端口。
  process.stdout.write(
    JSON.stringify({
      continue: false,
      decision: "deny",
      stopReason: "Token Matrix 本地协议适配器暂不可用。",
    }),
  );
}
