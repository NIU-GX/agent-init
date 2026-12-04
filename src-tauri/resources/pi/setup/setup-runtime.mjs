import { createHash, randomUUID } from "node:crypto";
import { spawn } from "node:child_process";
import { createReadStream, createWriteStream } from "node:fs";
import { mkdir, rename, rm } from "node:fs/promises";
import { join } from "node:path";
import { Transform, Readable } from "node:stream";
import { pipeline } from "node:stream/promises";

export async function digest(file, algorithm = "sha256") {
  const hash = createHash(algorithm);
  for await (const chunk of createReadStream(file)) hash.update(chunk);
  return hash.digest("hex");
}

export function clientEnvironment() {
  const env = { ...process.env };
  delete env.TOKEN_MATRIX_API_KEY;
  for (const name of Object.keys(env)) {
    if (name.startsWith("AGENT_INIT_") || name.startsWith("PI_CODING_AGENT_")) delete env[name];
  }
  return env;
}

export function execute(program, args, { cwd, signal, timeout = 120000, env = clientEnvironment() } = {}) {
  signal?.throwIfAborted();
  return new Promise((resolve, reject) => {
    const windows = process.platform === "win32";
    const child = spawn(program, args, {
      cwd,
      env,
      windowsHide: true,
      detached: !windows,
      stdio: ["ignore", "pipe", "pipe"],
    });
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

const limit = 1024 ** 3;
export function artifactChecksum(record) {
  if (record?.sha512 !== undefined && record.sha256 === undefined && /^[a-f0-9]{128}$/.test(record.sha512))
    return { algorithm: "sha512", expected: record.sha512 };
  if (record?.sha256 !== undefined && record.sha512 === undefined && /^[a-f0-9]{64}$/.test(record.sha256))
    return { algorithm: "sha256", expected: record.sha256 };
  throw new Error("invalidManifest");
}

export async function fetchArtifact(record, cache, signal, progress) {
  const { algorithm, expected } = artifactChecksum(record);
  await mkdir(cache, { recursive: true });
  const destination = join(cache, expected);
  if ((await digest(destination, algorithm).catch(() => "")) === expected) return destination;
  let last;
  for (const source of record.urls) {
    const stage = destination + "." + randomUUID() + ".part";
    try {
      let url = new URL(source);
      const allowed = new Set([url.origin, ...record.redirectOrigins]);
      const timeout = AbortSignal.timeout(600000);
      const abort = signal ? AbortSignal.any([signal, timeout]) : timeout;
      for (let hop = 0; hop < 8; hop++) {
        if (url.protocol !== "https:" || url.username || url.password || !allowed.has(url.origin))
          throw new Error("downloadOrigin");
        const response = await fetch(url, { redirect: "manual", signal: abort });
        if (response.status >= 300 && response.status < 400 && response.headers.has("location")) {
          await response.body?.cancel();
          url = new URL(response.headers.get("location"), url);
          continue;
        }
        if (!response.ok || !response.body) throw new Error("artifactHttp");
        const total = Number(response.headers.get("content-length")) || undefined;
        if (total > limit) throw new Error("artifactSize");
        let downloaded = 0,
          lastUpdate = 0;
        const hash = createHash(algorithm);
        const count = new Transform({
          transform(data, _encoding, done) {
            downloaded += data.length;
            if (downloaded > limit) return done(new Error("artifactSize"));
            hash.update(data);
            if (Date.now() - lastUpdate > 300) {
              progress(downloaded, total);
              lastUpdate = Date.now();
            }
            done(null, data);
          },
        });
        await pipeline(
          Readable.fromWeb(response.body),
          count,
          createWriteStream(stage, { flags: "wx", mode: 0o600 }),
          { signal: abort },
        );
        if (hash.digest("hex") !== expected) throw new Error("digestMismatch");
        await rename(stage, destination);
        progress(downloaded, total);
        return destination;
      }
      throw new Error("downloadRedirect");
    } catch (error) {
      signal?.throwIfAborted();
      last = error;
    } finally {
      await rm(stage, { force: true });
    }
  }
  throw last ?? new Error("artifactHttp");
}
