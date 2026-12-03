// 通过已绑定的 Gemini 安装读取其凭据后端。stdin 传入密钥，stdout 只返回状态。
import { createHash, randomUUID } from "node:crypto";
import { readdir, readFile, rename, writeFile, unlink } from "node:fs/promises";
import { dirname, join } from "node:path";
import { pathToFileURL } from "node:url";
import { createInterface } from "node:readline";

// Gemini 的存储模块可能输出诊断，协议管道只传输本适配器的状态。
console.log = console.info = console.debug = () => {};
const [entry, action, settingsPath] = process.argv.slice(1);
const lines = createInterface({ input: process.stdin, terminal: false })[Symbol.asyncIterator]();
const digest = (value) => createHash("sha256").update(value).digest("hex");
const managedLine = (line) =>
  /^(?:export\s+)?(?:GOOGLE_GEMINI_BASE_URL|TOKEN_MATRIX_GEMINI_AUTH|GEMINI_API_KEY|GEMINI_MODEL)\s*=/.test(
    line.trim(),
  );
async function restoreRouting(saved) {
  const envPath = join(dirname(settingsPath), ".env");
  const env = await readFile(envPath, "utf8");
  const raw = await readFile(settingsPath, "utf8");
  const settings = JSON.parse(raw);
  const current = {
    auth: settings.security?.auth?.selectedType ?? null,
    model: settings.model?.name ?? null,
  };
  const routingMatches =
    JSON.stringify(current) === JSON.stringify(saved.installedRouting.settings) &&
    JSON.stringify(env.split(/\r?\n/).filter(managedLine)) === JSON.stringify(saved.installedRouting.env);
  async function update(path, before, after) {
    const tmp = path + "." + randomUUID() + ".tmp";
    await writeFile(tmp, after, { mode: 0o600, flag: "wx" });
    try {
      if ((await readFile(path, "utf8")) !== before) throw new Error();
      await rename(tmp, path);
    } finally {
      await unlink(tmp).catch(() => {});
    }
  }
  if (routingMatches) {
    const previous = saved.previousRouting;
    const lines = env
      .trimEnd()
      .split(/\r?\n/)
      .filter((line) => !managedLine(line))
      .concat(previous.env);
    await update(envPath, env, lines.join("\n") + "\n");
    for (const [parent, field, value] of [
      [settings.security.auth, "selectedType", previous.settings.auth],
      [settings.model, "name", previous.settings.model],
    ]) {
      if (value === null) delete parent[field];
      else parent[field] = value;
    }
  }
  let removedHook = false;
  if (saved.hook && Array.isArray(settings.hooks?.BeforeModel)) {
    const count = settings.hooks.BeforeModel.length;
    settings.hooks.BeforeModel = settings.hooks.BeforeModel.filter(
      (group) => JSON.stringify(group) !== JSON.stringify(saved.hook),
    );
    removedHook = count !== settings.hooks.BeforeModel.length;
    if (!settings.hooks.BeforeModel.length) delete settings.hooks.BeforeModel;
    if (!Object.keys(settings.hooks).length) delete settings.hooks;
  }
  if (routingMatches || removedHook)
    await update(settingsPath, raw, JSON.stringify(settings, null, 2) + "\n");
  return routingMatches;
}
async function run() {
  const core = (await readdir(dirname(entry))).sort().find((name) => /^core-[A-Z0-9]+\.js$/.test(name));
  if (!core) throw new Error();
  const { KeychainService } = await import(pathToFileURL(join(dirname(entry), core)).href);
  const vault = new KeychainService("gemini-cli-api-key");
  const account = "default-api-key",
    backup = "token-matrix-previous";
  const current = await vault.getPassword(account);
  const saved = JSON.parse((await vault.getPassword(backup)) || "null");
  async function restore(value, name = account) {
    if (value === null) await vault.deletePassword(name);
    else await vault.setPassword(name, value);
  }
  if (action === "remove") {
    if (saved) {
      const ours = current && digest(current) === saved.installed;
      if (ours || saved.bridge) {
        const restored = await restoreRouting(saved);
        if (ours) await restore(restored ? saved.previous : null);
        if (restored || saved.bridge) await vault.deletePassword(backup);
      }
    }
    process.stdout.write("ready\n");
    return;
  }
  const { key, bridge, hook, previous: before, installed: after } = JSON.parse((await lines.next()).value);
  if (!key) throw new Error();
  const localKey = bridge ? randomUUID() : null;
  const record = JSON.stringify({
    serverName: account,
    token: { accessToken: bridge ? localKey : key, tokenType: "ApiKey" },
    updatedAt: Date.now(),
  });
  const previous = saved && current && digest(current) === saved.installed ? saved.previous : current;
  const previousRouting =
    saved && current && digest(current) === saved.installed ? saved.previousRouting : before;
  await vault.setPassword(
    backup,
    JSON.stringify({
      previous,
      previousRouting,
      installedRouting: after,
      installed: digest(record),
      hook,
      ...(bridge && { bridge: { ...bridge, key, localKey } }),
    }),
  );
  let committed = false;
  try {
    await vault.setPassword(account, record);
    process.stdout.write("ready\n");
    committed = (await lines.next()).value === "commit";
  } finally {
    if (!committed) {
      if ((await vault.getPassword(account)) === record) await restore(current);
      await restore(saved ? JSON.stringify(saved) : null, backup);
    }
  }
}
try {
  await run();
} catch {
  process.exitCode = 1;
}
process.stdin.destroy();
