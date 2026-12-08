import { spawn } from "node:child_process";
import { join } from "node:path";

export function clientEnvironment() {
  const env = { ...process.env };
  delete env.TOKEN_MATRIX_API_KEY;
  for (const name of Object.keys(env)) {
    if (name.startsWith("AGENT_INIT_") || name.startsWith("PI_CODING_AGENT_")) delete env[name];
  }
  return env;
}

export function execute(program, args, { cwd, signal, timeout = 120000, env = clientEnvironment(), measureProbe = false } = {}) {
  signal?.throwIfAborted();
  return new Promise((resolve, reject) => {
    const windows = process.platform === "win32";
    const started = measureProbe ? performance.now() : 0;
    const elapsed = () => Math.floor(performance.now() - started);
    const child = spawn(program, args, {
      cwd,
      env,
      windowsHide: true,
      detached: !windows,
      stdio: ["ignore", "pipe", "pipe"],
    });
    const probeTiming = measureProbe ? { spawnMs: null, firstStdoutMs: null, exitMs: null } : undefined;
    if (probeTiming) {
      child.once("spawn", () => { probeTiming.spawnMs = elapsed(); });
      child.stdout.once("data", () => { probeTiming.firstStdoutMs = elapsed(); });
      child.once("exit", () => { probeTiming.exitMs = elapsed(); });
    }
    const chunks = { stdout: [], stderr: [] };
    let bytes = 0;
    let stopped;
    function stop(reason) {
      if (stopped || !child.pid) return;
      stopped = reason;
      if (windows) {
        const kill = spawn(
          join(process.env.SystemRoot, "System32/taskkill.exe"),
          ["/PID", String(child.pid), "/T", "/F"],
          { windowsHide: true, stdio: "ignore" },
        );
        kill.once("error", () => child.kill());
      } else {
        try {
          process.kill(-child.pid, "SIGKILL");
        } catch {
          child.kill();
        }
      }
    }
    const cancel = () => stop("cancelled");
    const timer = setTimeout(() => stop("processTimeout"), timeout);
    signal?.addEventListener("abort", cancel, { once: true });
    for (const name of Object.keys(chunks)) {
      child[name].on("data", (data) => {
        bytes += data.length;
        if (bytes > 1024 * 1024) stop("outputLimit");
        else chunks[name].push(data);
      });
    }
    child.once("error", reject);
    child.once("close", (code) => {
      clearTimeout(timer);
      signal?.removeEventListener("abort", cancel);
      if (stopped) reject(new Error(stopped));
      else
        resolve({
          code,
          ...(probeTiming && { probeTiming }),
          stdout: Buffer.concat(chunks.stdout).toString(),
          stderr: Buffer.concat(chunks.stderr).toString(),
        });
    });
  });
}

export function shell(command, options) {
  return process.platform === "win32"
    ? execute(
        join(process.env.SystemRoot, "System32/WindowsPowerShell/v1.0/powershell.exe"),
        ["-NoLogo", "-NoProfile", "-NonInteractive", "-Command", "$ErrorActionPreference='Stop'; " + command],
        options,
      )
    : execute("/bin/sh", ["-c", command], options);
}
