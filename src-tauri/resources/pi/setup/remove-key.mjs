// 由桌面密钥移除操作调用，兼容 0.1.2 的 Gemini 原生凭据记录。
import { createHash } from "node:crypto";
import { createReadStream } from "node:fs";
import { lstat, readFile, readdir, realpath, rm } from "node:fs/promises";
import { delimiter, dirname, isAbsolute, join, relative } from "node:path";
import { homedir } from "node:os";
import { routeDirectory } from "./gemini-binding.mjs";
import { clientEnvironment, digest, execute } from "./setup-runtime.mjs";

const root = process.argv[2];
const windows = process.platform === "win32";
const nodeName = windows ? "node.exe" : "node";
async function optional(file) {
  try {
    return await readFile(file, "utf8");
  } catch (error) {
    if (error.code === "ENOENT") return null;
    throw error;
  }
}
async function oldTreeDigest(files) {
  const hash = createHash("sha256");
  async function walk(dir) {
    for (const name of (await readdir(dir)).sort()) {
      const file = join(dir, name);
      const stat = await lstat(file);
      if (stat.isDirectory()) {
        await walk(file);
        continue;
      }
      if (!stat.isFile()) throw Error("installedModified");
      const size = Buffer.alloc(8);
      size.writeBigUInt64LE(BigInt(stat.size));
      hash
        .update(relative(files, file))
        .update(Buffer.from([0]))
        .update(size);
      for await (const chunk of createReadStream(file)) hash.update(chunk);
    }
  }
  await walk(files);
  return hash.digest("hex");
}
async function legacyEntry(target) {
  if (target.product !== "gemini-cli" || target.kind !== "cli") throw Error("invalidMarker");
  const dirs = (process.env.PATH || "").split(delimiter).filter(isAbsolute);
  if (windows && process.env.APPDATA) dirs.push(join(process.env.APPDATA, "npm"));
  dirs.push(join(homedir(), ".local/bin"));
  for (const bin of dirs) {
    const pkg = join(windows ? bin : join(dirname(bin), "lib"), "node_modules/@google/gemini-cli");
    const raw = await optional(join(pkg, "package.json"));
    if (!raw) continue;
    const meta = JSON.parse(raw);
    const entry = typeof meta.bin === "string" ? meta.bin : meta.bin?.gemini;
    if (
      meta.name !== "@google/gemini-cli" ||
      !["bundle/gemini.js", "dist/index.js"].includes(entry?.replace(/^\.\//, ""))
    )
      throw Error("unknownSource");
    for (const dir of [bin, ...dirs]) {
      const node = await realpath(join(dir, nodeName)).catch(() => null);
      if (node) return { program: node, script: join(pkg, entry) };
    }
  }
  const clients = join(root, "clients");
  for (const id of await readdir(clients)) {
    if (!/^[a-f0-9]{64}$/.test(id)) continue;
    const folder = join(clients, id),
      files = join(folder, "files");
    const meta = JSON.parse((await optional(join(folder, "client.json"))) || "{}");
    const script = join(files, "package/bundle/gemini.js");
    if ((meta.product && meta.product !== target.product) || !(await lstat(script).catch(() => null)))
      continue;
    if ((await oldTreeDigest(files)) !== (await optional(join(folder, "digest"))))
      throw Error("installedModified");
    return { program: join(files, nodeName), script };
  }
  throw Error("nativeCredentialUnavailable");
}

async function remove() {
  const fresh = join(root, "gemini-pi-binding.json"),
    old = join(root, "gemini-native-binding");
  const binding = await optional(fresh),
    previous = await optional(old);
  if (!binding && !previous) return;
  const { entry, settings } = binding
    ? JSON.parse(binding)
    : {
        entry: await legacyEntry(JSON.parse(previous)),
        settings: join(process.env.GEMINI_CLI_HOME || homedir(), ".gemini/settings.json"),
      };
  if (![entry.program, entry.script, settings].every((p) => typeof p === "string" && isAbsolute(p)))
    throw Error("invalidMarker");
  if (
    binding &&
    ((await digest(entry.program)) !== entry.hashes[0] || (await digest(entry.script)) !== entry.hashes[1])
  )
    throw Error("instanceChanged");
  const helper = await readFile(new URL("./gemini-credential.mjs", import.meta.url), "utf8");
  const env = clientEnvironment();
  env.GEMINI_CLI_HOME = dirname(dirname(settings));
  delete env.BUN_BE_BUN;
  delete env.NODE_OPTIONS;
  delete env.NODE_PATH;
  const run = await execute(
    entry.program,
    ["--input-type=module", "--eval", helper, "--", entry.script, process.argv[4] === "restore" ? "restore" : "remove", settings],
    { env, timeout: 30000 },
  );
  if (run.code === 2) throw Error("restoreConflict");
  if (run.code !== 0 || run.stdout.trim() !== "ready") throw Error("storage");
  if (entry.bridge) await rm(routeDirectory(root, entry.bridge.id), { recursive: true, force: true });
  await rm(fresh, { force: true });
  await rm(old, { force: true });
}
try {
  if (process.argv[4] === "restore" && process.argv[3] !== "gemini") {
    const { restoreConfig } = await import("./connection.mjs");
    await restoreConfig(root, process.argv[3]);
  } else if (["codex", "claude"].includes(process.argv[3])) {
    const { removeFileKey } = await import("./connection.mjs");
    await removeFileKey(root, process.argv[3]);
  } else if (process.argv[3] === "antigravity") {
    const { removeAgyKey } = await import("./connection.mjs");
    await removeAgyKey(root);
  } else await remove();
} catch (error) {
  process.exitCode = ["configConflict", "restoreConflict"].includes(error.message) ? 2 : 1;
}
