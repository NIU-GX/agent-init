import { digest } from "./setup-runtime.mjs";
import { randomUUID } from "node:crypto";
import { createServer } from "node:net";
import { copyFile, lstat, mkdir, readFile, realpath, rm, writeFile } from "node:fs/promises";
import { delimiter, dirname, isAbsolute, join } from "node:path";

const routeResources = ["gemini-route.mjs", "gemini-bridge.mjs"];
const windows = process.platform === "win32";
const node = windows ? "node.exe" : "node";
export async function previousBinding(root) {
  try {
    return JSON.parse(await readFile(join(root, "gemini-pi-binding.json"), "utf8"));
  } catch (e) {
    if (e.code === "ENOENT") return null;
    throw e;
  }
}
const exists = (p) =>
  lstat(p).then(
    () => true,
    (e) => {
      if (e.code === "ENOENT" || e.code === "ENOTDIR") return false;
      throw e;
    },
  );
export async function locateGemini(ctx) {
  const dirs = [...new Set((process.env.PATH || "").split(delimiter).filter(isAbsolute))];
  const managed = join(ctx.root, "bin");
  const candidates = new Map();
  for (const dir of dirs) {
    const suffixes = windows ? [".ps1", ".exe", ".cmd", ".bat"] : [""];
    for (const ext of suffixes) {
      const command = join(dir, "gemini" + ext);
      if (!(await exists(command))) continue;
      const realDir = await realpath(dir);
      const key = windows ? realDir.toLowerCase() : realDir;
      if (!candidates.has(key)) candidates.set(key, { dir, command });
      // npm 自身提供 ps1 和 cmd。同名的原生程序或不同目录的入口需要进一步识别。
      if (windows && [".exe", ".bat"].includes(ext)) return null;
    }
  }
  if (candidates.size !== 1) return null;
  const [{ dir, command }] = candidates.values();
  const pkg = join(windows ? dir : join(dirname(dir), "lib"), "node_modules/@google/gemini-cli");
  if (await exists(join(pkg, "package.json"))) {
    const meta = JSON.parse(await readFile(join(pkg, "package.json"), "utf8"));
    const bin = typeof meta.bin === "string" ? meta.bin : meta.bin?.gemini;
    if (meta.name !== "@google/gemini-cli" || !/^(?:\.\/)?(?:bundle\/gemini\.js|dist\/index\.js)$/.test(bin))
      return null;
    const script = join(pkg, bin);
    if (windows) {
      if (
        command.endsWith(".exe") ||
        !(await readFile(command, "utf8"))
          .replaceAll("\\", "/")
          .includes("node_modules/@google/gemini-cli/" + bin.replace(/^\.\//, ""))
      )
        return null;
    } else if ((await realpath(command)) !== (await realpath(script))) return null;
    for (const d of [dir, ...dirs])
      if (await exists(join(d, node))) return { program: join(d, node), script };
  }
  if (!windows || command.toLowerCase().endsWith(".cmd")) {
    const known = dir === managed || (await previousBinding(ctx.root));
    if (!known) return null;
    // 仅识别至多两个带引号的绝对路径组成的已知包装器。复杂或第三方入口交回 Skill。
    const raw = (await readFile(command, "utf8")).trim();
    const match = windows
      ? raw.match(
          /^@echo off\r?\n(?:setlocal DisableDelayedExpansion\r?\n)?"([^"\r\n]+)" "([^"\r\n]+)" %\*$/i,
        )
      : raw.match(/^#!\/bin\/sh\nexec '([^'\n]+)' '([^'\n]+)' "\$@"$/);
    if (match && isAbsolute(match[1]) && isAbsolute(match[2])) return { program: match[1], script: match[2] };
  }
  return null;
}
export function routeDirectory(root, id) {
  if (!/^[0-9a-f]{8}(?:-[0-9a-f]{4}){3}-[0-9a-f]{12}$/.test(id)) throw Error("invalidMarker");
  return join(root, "gemini-routes", id);
}
export function hookFor(root, entry, bridge) {
  const quote = (s) => {
    if (windows) {
      if (/["%!\r\n`$]/.test(s)) throw Error("profileWrite");
      return '"' + s.replaceAll("\\", "/") + '"';
    }
    return "'" + s.replaceAll("'", "'\\''") + "'";
  };
  return {
    hooks: [
      {
        name: "token-matrix-" + bridge.id,
        type: "command",
        command:
          (windows ? "& " : "") +
          quote(entry.program) +
          " " +
          quote(join(routeDirectory(root, bridge.id), "gemini-route.mjs")) +
          " " +
          quote(entry.script),
        timeout: 15000,
      },
    ],
  };
}
export function updateHook(text, oldHook, nextHook) {
  const doc = JSON.parse(text);
  const groups = doc.hooks?.BeforeModel ?? [];
  if (!Array.isArray(groups)) throw Error("configConflict");
  const remaining = groups.filter((g) => !oldHook || JSON.stringify(g) !== JSON.stringify(oldHook));
  if (nextHook) {
    if (doc.hooksConfig?.enabled === false || doc.hooksConfig?.disabled?.includes(nextHook.hooks[0].name))
      throw Error("configConflict");
    remaining.push(nextHook);
  }
  if (remaining.length) {
    doc.hooks ??= {};
    doc.hooks.BeforeModel = remaining;
  } else if (doc.hooks) {
    delete doc.hooks.BeforeModel;
    if (!Object.keys(doc.hooks).length) delete doc.hooks;
  }
  return JSON.stringify(doc, null, 2) + "\n";
}
export async function createRoute(ctx, entry, model, protocol) {
  const socket = createServer();
  await new Promise((ok, fail) => socket.once("error", fail).listen(0, "127.0.0.1", ok));
  const port = socket.address().port;
  await new Promise((ok) => socket.close(ok));
  const bridge = { id: randomUUID(), port, protocol };
  const dir = routeDirectory(ctx.root, bridge.id);
  await mkdir(dir, { recursive: true, mode: 0o700 });
  try {
    for (const file of routeResources) await copyFile(new URL(file, import.meta.url), join(dir, file));
    bridge.hashes = await Promise.all(routeResources.map((name) => digest(join(dir, name))));
    await writeFile(
      join(dir, "route.json"),
      JSON.stringify({ ...bridge, script: entry.script, gateway: ctx.binding.baseUrl, model }),
      { mode: 0o600 },
    );
    return bridge;
  } catch (e) {
    await rm(dir, { recursive: true, force: true });
    throw e;
  }
}
