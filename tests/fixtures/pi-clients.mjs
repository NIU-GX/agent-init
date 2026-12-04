import { parseSkill } from "../../scripts/package-skills.mjs";
import { createHash, randomUUID } from "node:crypto";
import { agyProfiles, environmentFile, profileBlock, userEnvironment } from "../../src-tauri/resources/pi/setup/agy-environment.mjs";
// 在随包 Pi 的 Bun 运行时验证配置格式、客户端探针和移除凭据，使用隔离的用户目录。
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { mkdtemp, mkdir, writeFile, readFile, rm, rename, symlink, chmod, copyFile, stat } from "node:fs/promises";
import { setTimeout as delay } from "node:timers/promises";
import { delimiter, dirname, join } from "node:path";
import { tmpdir } from "node:os";
import { fileURLToPath } from "node:url";
import {
  drafts,
  restoreConfig,
  removeAgyKey,
  removeFileKey,
  prepareGemini,
  verifyClient,
  validateLaunch,
} from "../../src-tauri/resources/pi/setup/connection.mjs";
import {
  clientEnvironment,
  digest,
  execute,
  fetchArtifact,
} from "../../src-tauri/resources/pi/setup/setup-runtime.mjs";

const root = await mkdtemp(join(tmpdir(), "pi-clients-"));
const key = "fixture-only-api-key",
  node = Bun.which("node");
const target = { version: "1.2.3", kind: "cli", runtimes: [] };
const helper = join(root, "fixture helper");
const model = "fixture-model";
const windows = process.platform === "win32";
const profile = join(root, "home");
for (const name of ["HOME", "USERPROFILE", "GEMINI_CLI_HOME"]) process.env[name] = profile;
process.env.CODEX_HOME = join(profile, ".codex");
process.env.TOKEN_MATRIX_API_KEY = key;
delete process.env.GEMINI_API_KEY;
delete process.env.GOOGLE_GEMINI_BASE_URL;
const client = `
import fs from "node:fs";
import {join} from "node:path";
const args=process.argv.slice(2);
if(args.includes("--version")) { console.log("1.2.3"); process.exit(0); }
if(process.env.TOKEN_MATRIX_API_KEY || !args.includes("--json") && !args.includes("--output-format")) process.exit(1);
const answer=args.find(s=>s.startsWith("Reply with only ")).slice("Reply with only ".length);
if(args[0] === "exec"){
  if(!fs.readFileSync(join(process.env.CODEX_HOME,"config.toml"),"utf8").includes("fixture-model")) process.exit(2);
  console.log(JSON.stringify({type:"item.completed",item:{type:"agent_message",text:answer}}));
  console.log(JSON.stringify({type:"turn.completed"}));
}else{
  const dir=join(process.env.GEMINI_CLI_HOME,".gemini");
  const {model}=JSON.parse(fs.readFileSync(join(dir,"settings.json")));
  if(model.name!=="fixture-model" || !fs.existsSync(join(dir,"fixture-vault.json"))) process.exit(3);
  console.log(JSON.stringify({response:answer}));
}`;
function context(platform, protocol) {
  return {
    platform,
    fileCredential: platform === "codex" || platform === "claude",
    root,
    helper,
    target: { ...target, connection: { protocol } },
    binding: { protocol, model, baseUrl: "https://token-matrix.com" },
    candidates: [],
  };
}
async function checkCodex() {
  const ctx = context("codex", "responses");
  const prefix = join(root, "prefix"),
    modules = windows ? join(prefix, "node_modules") : join(prefix, "lib/node_modules");
  const pkg = join(modules, "@openai/codex");
  const script = join(pkg, "bin/codex.js");
  await mkdir(join(pkg, "bin"), { recursive: true });
  await writeFile(
    join(pkg, "package.json"),
    JSON.stringify({
      type: "module",
      name: "@openai/codex",
      version: "1.2.3",
      bin: { codex: "bin/codex.js" },
    }),
  );
  await writeFile(script, client);
  if (windows) await writeFile(join(prefix, "codex.cmd"), "node_modules/@openai/codex/bin/codex.js");
  else {
    await mkdir(join(prefix, "bin"));
    await symlink(script, join(prefix, "bin/codex"));
  }
  const active = join(process.env.CODEX_HOME, "config.toml");
  await mkdir(process.env.CODEX_HOME, { recursive: true });
  await writeFile(active, 'theme = "dark"\n');
  const staged = await drafts(ctx, root);
  const draft = await readFile(staged.info.drafts[0], "utf8");
  assert.ok(draft.includes("<YOUR_API_KEY>") && !draft.includes(key) && !draft.includes("theme"));
  const entry = await verifyClient(ctx, staged, { program: node, script });
  const data = Bun.TOML.parse(await readFile(active, "utf8"));
  assert.equal(data.theme, "dark");
  assert.equal(data.model_provider, "OpenAI");
  assert.equal(data.model_providers.OpenAI.experimental_bearer_token, key);
  assert.equal(data.model_providers.OpenAI.model_catalog_url, "https://token-matrix.com/v1/models");
  await validateLaunch(ctx, entry, createHash("sha256").update(process.env.TOKEN_MATRIX_API_KEY).digest("hex"));
  const installed = await readFile(active, "utf8");
  await verifyClient(ctx, await drafts(ctx, root), { program: node, script });
  assert.equal(await readFile(active, "utf8"), installed);
  process.env.TOKEN_MATRIX_API_KEY = key + "-rotated";
  await verifyClient(ctx, await drafts(ctx, root), { program: node, script });
  const rotated = await readFile(active, "utf8");
  assert.equal(Bun.TOML.parse(rotated).model_providers.OpenAI.experimental_bearer_token, key + "-rotated");
  const history = JSON.parse(await readFile(join(root, "connection-codex.saved"), "utf8"));
  assert.equal(history.layers.length, 1);
  await writeFile(active, rotated.replace(key + "-rotated", "user-owned"));
  await assert.rejects(validateLaunch(ctx, entry, createHash("sha256").update(process.env.TOKEN_MATRIX_API_KEY).digest("hex")), /configConflict/);
  await assert.rejects(removeFileKey(root, "codex"), /configConflict/);
  await assert.rejects(restoreConfig(root, "codex"), /restoreConflict/);
  await writeFile(active, rotated + '\n[plugins.example]\nenabled = true\n');
  await removeFileKey(root, "codex");
  assert.equal(Bun.TOML.parse(await readFile(active, "utf8")).model_providers.OpenAI.experimental_bearer_token, undefined);
  await restoreConfig(root, "codex");
  assert.deepEqual(Bun.TOML.parse(await readFile(active, "utf8")), { theme: "dark", plugins: {example: {enabled:true}} });
  process.env.TOKEN_MATRIX_API_KEY = key;
  await assert.rejects(readFile(join(root, "connection-codex.saved")), { code: "ENOENT" });
}
async function checkGemini() {
  const ctx = context("gemini", "gemini");
  const dir = join(root, "gemini-install"),
    pkg = join(dir, "package"),
    bundle = join(pkg, "bundle"),
    script = join(bundle, "gemini.js");
  await mkdir(bundle, { recursive: true });
  await writeFile(
    join(pkg, "package.json"),
    JSON.stringify({
      type: "module",
      name: "@google/gemini-cli",
      version: "1.2.3",
      bin: { gemini: "bundle/gemini.js" },
    }),
  );
  await writeFile(script, client);
  await writeFile(
    join(bundle, "core-FIXTURE.js"),
    `
    import fs from "node:fs";
    import {join} from "node:path";
    const path=join(process.env.GEMINI_CLI_HOME,".gemini/fixture-vault.json");
    export class KeychainService{
      read(){return fs.existsSync(path)?JSON.parse(fs.readFileSync(path)):{}}
      async getPassword(k){return this.read()[k]??null}
      async setPassword(k,v){const d=this.read();d[k]=v;fs.writeFileSync(path,JSON.stringify(d))}
      async deletePassword(k){const d=this.read();delete d[k];fs.writeFileSync(path,JSON.stringify(d))}
    }`,
  );
  const cache = join(root, "artifacts"),
    tar = join(dir, "client.tgz");
  await mkdir(cache, { recursive: true });
  execFileSync("tar", ["-czf", tar, "-C", dir, "package"]);
  const sha256 = await digest(tar);
  await rename(tar, join(cache, sha256));
  ctx.target.artifact = { install: { operation: "extractPackage" }, urls: [], redirectOrigins: [], sha256 };
  const staged = await drafts(ctx, root);
  await writeFile(
    staged.info.drafts[0],
    JSON.stringify({
      model: { name: model },
      security: { auth: { selectedType: "${TOKEN_MATRIX_GEMINI_AUTH:-gateway}" } },
    }),
  );
  await writeFile(
    staged.info.drafts[1],
    "GOOGLE_GEMINI_BASE_URL=https://token-matrix.com\nTOKEN_MATRIX_GEMINI_AUTH=gemini-api-key\n",
  );
  const entry = await verifyClient(ctx, staged, { program: node, script });
  assert.equal(entry.model, model);
  const settings = join(profile, ".gemini/settings.json"),
    vault = join(profile, ".gemini/fixture-vault.json");
  assert.ok((await readFile(vault, "utf8")).includes(key));
  const remove = fileURLToPath(new URL("../../src-tauri/resources/pi/setup/remove-key.mjs", import.meta.url));
  execFileSync(process.execPath, [remove, root], { env: { ...process.env, BUN_BE_BUN: "1" } });
  assert.deepEqual(JSON.parse(await readFile(vault, "utf8")), {});
  assert.equal(JSON.parse(await readFile(settings, "utf8")).security.auth.selectedType, undefined);
  const envFile = join(profile, ".gemini/.env");
  await rm(settings);
  await rm(envFile);
  const second = await drafts(ctx, root);
  for (const [i, draft] of second.info.drafts.entries())
    await writeFile(draft, await readFile(staged.info.drafts[i]));
  await verifyClient(ctx, second, { program: node, script });
  const restore = () => execFileSync(process.execPath, [remove, root, "gemini", "restore"],
    { env: { ...process.env, BUN_BE_BUN: "1" } });
  const installedEnv = await readFile(envFile, "utf8");
  await writeFile(envFile, "GOOGLE_GEMINI_BASE_URL=https://example.invalid\n");
  assert.throws(restore, error => error.status === 2);
  assert.ok((await readFile(vault, "utf8")).includes(key));
  await writeFile(envFile, installedEnv);
  await restore();
  for (const path of [settings, envFile]) await assert.rejects(readFile(path), { code: "ENOENT" });
  assert.deepEqual(JSON.parse(await readFile(vault, "utf8")), {});
}
async function checkAgyShells() {
  if (windows) return;
  const dir = join(root, "shell user's data");
  const values = "https://example.invalid\nfixture-$-quoted-'Key\n";
  await mkdir(dir);
  await writeFile(environmentFile(dir), values, {mode: 0o600});
  for (const shell of ["bash", "sh", "zsh", "fish"]) {
    const program = Bun.which(shell);
    if (!program) continue;
    const env = { ...process.env, SHELL: program, HOME: dir, ZDOTDIR: dir, XDG_CONFIG_HOME: dir };
    delete env.GEMINI_API_KEY;
    delete env.GOOGLE_GEMINI_BASE_URL;
    const paths = agyProfiles(env);
    const profile = paths[0];
    await mkdir(dirname(profile), {recursive: true});
    await writeFile(profile, profileBlock(profile, dir));
    const print = 'printf "%s\\n%s\\n" "$GOOGLE_GEMINI_BASE_URL" "$GEMINI_API_KEY"';
    const args = shell === "sh" ? ["-c", '. "$HOME/.profile"; ' + print] :
      shell === "fish" ? ["-c", print] : ["-ic", print];
    const result = await execute(program, args, {env});
    assert.equal(result.code, 0, shell);
    assert.equal(result.stdout, values, shell);
  }
}
async function checkAntigravity() {
  const ctx = context("antigravity", "gemini");
  ctx.target.product = "antigravity-cli";
  const model = ctx.binding.model = "gemini-fixture";
  const dir = join(profile, ".gemini", "antigravity-cli");
  const settings = join(dir, "settings.json");
  await mkdir(dir, { recursive: true });
  if (windows) process.env.AGENT_INIT_TEST_AGY_REGISTRY = randomUUID();
  else process.env.SHELL = "/bin/bash";
  const before = JSON.stringify({ theme: "dark", modelProvider: "gemini" });
  const config = join(profile, ".gemini", "config", "config.json");
  const previous = JSON.stringify({ plugins: {}, gateway: { apiKey: "previous" } });
  await mkdir(join(profile, ".gemini", "config"), { recursive: true });
  await writeFile(config, previous);
  await writeFile(settings, before);
  const stage = await drafts(ctx, root);
  const draft = await readFile(stage.info.drafts[0], "utf8");
  assert.equal(JSON.parse(draft).modelProvider, "gemini");
  assert.equal(stage.info.drafts.length, 1);
  assert.ok(!draft.includes(key) && !draft.includes("previous"));
  await assert.rejects(
    verifyClient(ctx, stage, { program: node, script: fileURLToPath(import.meta.url) }),
    /unknownSource/,
  );
  assert.equal(await readFile(settings, "utf8"), before);
  const source = process.env.AGENT_INIT_TEST_AGY_BINARY;
  if (!source) return;

  const program = join(root, windows ? "agy.exe" : "agy");
  await copyFile(source, program);
  if (!windows) await chmod(program, 0o755);
  let matches = 0;
  let replyCorrectly = false;
  const server = Bun.serve({
    hostname: "127.0.0.1",
    port: 0,
    async fetch(request) {
      if (new URL(request.url).pathname !== "/v1beta/models/" + model + ":streamGenerateContent")
        return new Response(null, { status: 404 });
      assert.equal(request.headers.get("x-goog-api-key"), key);
      const answer = (await request.text()).match(/Reply with only (OK-[\da-f]+)/)?.[1];
      assert.ok(answer);
      matches++;
      const content = { role: "model", parts: [{ text: replyCorrectly ? answer : "incorrect" }] };
      const body = JSON.stringify({ candidates: [{ content, finishReason: "STOP" }] });
      return new Response("data: " + body + "\n\n", { headers: { "content-type": "text/event-stream" } });
    },
  });
  ctx.binding.baseUrl = server.url.origin;
  // 将真实 agy 的缓存与更新检查也隔离在测试目录和本地服务。
  const replacements = {
    APPDATA: profile,
    LOCALAPPDATA: profile,
    HTTPS_PROXY: server.url.origin,
    HTTP_PROXY: server.url.origin,
    NO_PROXY: "127.0.0.1,localhost",
  };
  const old = Object.fromEntries(Object.keys(replacements).map((name) => [name, process.env[name]]));
  try {
    Object.assign(process.env, replacements);
    const version = await execute(program, ["--version"]);
    assert.equal(version.code, 0);
    ctx.target.version = version.stdout.trim();
    ctx.target.artifact = { sha256: await digest(program), install: { operation: "copyExecutable" } };
    const verify = async () => verifyClient(ctx, await drafts(ctx, root), { program });
    const launcher = windows ? join(root, "agy.ps1") : join(root, "terminal", "antigravity", "agy");
    if (!windows) await mkdir(join(root, "terminal", "antigravity"), { recursive: true });
    const oldLauncher = windows ? "\uFEFF# Token Matrix / Antigravity CLI\r\n" : "#!/bin/sh\n# Token Matrix / Antigravity CLI\n";
    await writeFile(launcher, oldLauncher);
    const bashrc = join(profile, ".bashrc");
    if (!windows) {
      await writeFile(bashrc, "# existing\n");
      await chmod(bashrc, 0o640);
    }
    await assert.rejects(verify(), /probeResponse/);
    assert.equal(await readFile(settings, "utf8"), before);
    const rolledBack = JSON.parse(await readFile(config, "utf8"));
    assert.deepEqual(rolledBack.gateway, JSON.parse(previous).gateway);
    assert.equal(rolledBack.models, undefined);
    assert.ok(!(await readFile(config, "utf8")).includes(key));
    assert.equal(await readFile(launcher, "utf8"), oldLauncher);
    if (windows) assert.equal(userEnvironment(), null);
    else assert.equal(await readFile(bashrc, "utf8"), "# existing\n");

    replyCorrectly = true;
    const entry = await verify();
    assert.equal(entry.model, model);
    assert.deepEqual(JSON.parse(await readFile(settings, "utf8")), {
      theme: "dark", modelProvider: "gemini",
    });
    const installed = JSON.parse(await readFile(config, "utf8"));
    assert.deepEqual(installed.plugins, rolledBack.plugins);
    assert.equal(installed.gateway.apiKey, "previous");
    if (!windows) {
      assert.equal((await stat(environmentFile(root))).mode & 0o777, 0o600);
      assert.equal((await stat(bashrc)).mode & 0o777, 0o640);
      assert.ok(!(await readFile(bashrc, "utf8")).includes(key));
      process.env.SHELL = "/bin/zsh";
    }
    await validateLaunch(ctx, entry);
    if (windows) await assert.rejects(readFile(launcher), { code: "ENOENT" });
    const env = clientEnvironment();
    env.PATH = (windows ? root : join(root, "terminal", "antigravity")) + delimiter + env.PATH;
    delete env.GEMINI_API_KEY;
    delete env.GOOGLE_GEMINI_BASE_URL;
    const args = ["--model", "gemini-api://" + model, "-p", "Reply with only OK-abcd", "--output-format", "json", "--print-timeout", "30s"];
    let cold;
    if (windows) {
      [env.GOOGLE_GEMINI_BASE_URL, env.GEMINI_API_KEY] = userEnvironment().split("\n");
      cold = await execute("agy", args, { env, cwd: profile });
    } else {
      cold = await execute("/bin/bash", ["-c", '. "$HOME/.bashrc"; exec agy "$@"', "agy", ...args], { env, cwd: profile });
    }
    assert.equal(cold.code, 0, cold.stderr);
    assert.equal(JSON.parse(cold.stdout).response.trim(), "OK-abcd");
    assert.ok(matches >= 3);
    await removeAgyKey(ctx.root);
    if (windows) assert.equal(userEnvironment(), null);
    else {
      await assert.rejects(readFile(environmentFile(root)), { code: "ENOENT" });
      assert.equal(await readFile(bashrc, "utf8"), "# existing\n");
    }
    await assert.rejects(readFile(join(root, "connection-antigravity.saved")), { code: "ENOENT" });
    assert.ok(!(await readFile(config, "utf8")).includes(key));
    assert.deepEqual(JSON.parse(await readFile(config, "utf8")).plugins, installed.plugins);
    ctx.target.artifact.sha256 = "0".repeat(64);
    await assert.rejects(validateLaunch(ctx, entry), /unknownSource/);
  } finally {
    server.stop(true);
    for (const [name, value] of Object.entries(old)) {
      if (value === undefined) delete process.env[name];
      else process.env[name] = value;
    }
  }
}
async function checkPublicGemini() {
  const { manifest } = parseSkill(await readFile(new URL("../../skills/setup-gemini/SKILL.md", import.meta.url), "utf8"));
  const os = { win32: "windows", darwin: "macos", linux: "linux" }[process.platform];
  const ctx = context("gemini", "gemini");
  ctx.target = manifest.targets.find((t) => t.product === "gemini-cli" && t.os === os && t.arch === process.arch);
  const cache = join(root, "artifacts"),
    folder = join(root, "public-gemini");
  await mkdir(folder);
  const [runtime] = ctx.target.runtimes;
  for (const item of [ctx.target.artifact, runtime.artifact]) {
    const dest = join(cache, item.sha256);
    if (process.env.AGENT_INIT_TEST_ARTIFACTS)
      await copyFile(join(process.env.AGENT_INIT_TEST_ARTIFACTS, item.sha256), dest);
    const file = await fetchArtifact(item, cache, undefined, () => {});
    const args = ["-xf", file, "-C", folder];
    if (item.install.member) args.push(item.install.member);
    execFileSync("tar", args);
  }
  const program = join(folder, runtime.artifact.install.member),
    script = join(folder, "package/bundle/gemini.js");
  if (!windows) await chmod(program, 0o755);
  const previousHome = process.env.GEMINI_CLI_HOME;
  const privateHome = join(root, "public-home");
  process.env.GEMINI_CLI_HOME = process.env.HOME = process.env.USERPROFILE = privateHome;
  process.env.GEMINI_FORCE_FILE_STORAGE = "true";
  let requests = 0,
    nativeStatus = 200,
    responsesAvailable = false,
    chatAvailable = true;
  const paths = [];
  const server = Bun.serve({
    hostname: "127.0.0.1",
    port: 0,
    async fetch(request) {
      const path = new URL(request.url).pathname;
      paths.push(path);
      if (path === "/v1/responses" || path === "/v1/chat/completions") {
        assert.equal(request.headers.get("authorization"), "Bearer " + key);
        if (path === "/v1/responses" ? !responsesAvailable : !chatAvailable)
          return Response.json({ error: { message: "route unavailable" } }, { status: 400 });
        const body = await request.json();
        assert.equal(body.model, model);
        const answer = JSON.stringify(body).match(/Reply with only (OK-[\da-f]+)/)?.[1];
        if (path === "/v1/responses")
          return Response.json({
            output: [{ type: "message", content: [{ type: "output_text", text: answer }] }],
          });
        return Response.json({ choices: [{ message: { content: answer }, finish_reason: "stop" }] });
      }
      if (nativeStatus === 401)
        return Response.json(
          { error: { code: 401, message: "Unauthorized", status: "UNAUTHENTICATED" } },
          { status: 401 },
        );
      if (nativeStatus === 400)
        return Response.json(
          {
            error: { code: 400, message: "API key group platform is not gemini", status: "INVALID_ARGUMENT" },
          },
          { status: 400 },
        );
      if (
        request.headers.get("x-goog-api-key") !== key ||
        !new URL(request.url).pathname.includes("/models/" + model + ":streamGenerateContent")
      )
        return new Response(null, { status: 403 });
      const body = JSON.stringify(await request.json());
      const answer = body.match(/Reply with only (OK-[\da-f]+)/)?.[1];
      if (!answer) return new Response(null, { status: 400 });
      requests++;
      const response = {
        candidates: [
          { content: { role: "model", parts: [{ text: answer }] }, finishReason: "STOP", index: 0 },
        ],
      };
      return new Response("data: " + JSON.stringify(response) + "\n\n", {
        headers: { "content-type": "text/event-stream" },
      });
    },
  });
  const settings = join(privateHome, ".gemini/settings.json");
  const userHooks = { BeforeTool: [{ matcher: "fixture-only", hooks: [] }] };
  await mkdir(join(privateHome, ".gemini"), { recursive: true });
  await writeFile(settings, JSON.stringify({ hooks: userHooks }));
  async function stopWorker(port) {
    for (let i = 0; i < 60; i++) {
      try {
        await fetch("http://127.0.0.1:" + port + "/ready/fixture", { signal: AbortSignal.timeout(300) });
      } catch {
        return;
      }
      await delay(100);
    }
    assert.fail("旧的本地适配器仍在监听");
  }
  async function removeBinding(entry) {
    execFileSync(
      process.execPath,
      [fileURLToPath(new URL("../../src-tauri/resources/pi/setup/remove-key.mjs", import.meta.url)), root],
      { env: { ...process.env, BUN_BE_BUN: "1" } },
    );
    await stopWorker(entry.bridge.port);
    assert.deepEqual(JSON.parse(await readFile(settings, "utf8")).hooks, userHooks);
    await assert.rejects(readFile(join(root, "gemini-routes", entry.bridge.id, "route.json")), {
      code: "ENOENT",
    });
  }
  try {
    ctx.binding.baseUrl = new URL(server.url).origin;
    const stage = await drafts(ctx, root);
    await writeFile(
      stage.info.drafts[0],
      JSON.stringify({
        model: { name: model },
        security: { auth: { selectedType: "${TOKEN_MATRIX_GEMINI_AUTH:-gateway}" } },
      }),
    );
    await writeFile(
      stage.info.drafts[1],
      "GOOGLE_GEMINI_BASE_URL=" + ctx.binding.baseUrl + "\nTOKEN_MATRIX_GEMINI_AUTH=gemini-api-key\n",
    );
    const entry = await verifyClient(ctx, stage, { program, script });
    assert.ok(requests > 0);
    await validateLaunch(ctx, entry);
    nativeStatus = 400;
    paths.length = 0;
    const nativeTexts = await Promise.all(stage.info.drafts.map((path) => readFile(path, "utf8")));
    const bin = join(root, "bin");
    await mkdir(bin);
    const shim = join(bin, windows ? "gemini.cmd" : "gemini");
    await writeFile(
      shim,
      windows
        ? `@echo off\r\n"${program}" "${script}" %*\r\n`
        : `#!/bin/sh\nexec '${program}' '${script}' "$@"\n`,
      { mode: 0o755 },
    );
    const originalPath = process.env.PATH;
    const fixturePath = [
      bin,
      ...(windows
        ? [
            join(process.env.SystemRoot, "System32"),
            join(process.env.SystemRoot, "System32/WindowsPowerShell/v1.0"),
          ]
        : ["/usr/bin", "/bin"]),
    ].join(delimiter);
    process.env.PATH = fixturePath;
    const attempts = [];
    let recovered;
    const started = performance.now();
    try {
      recovered = await prepareGemini(ctx, root, {}, undefined, (e) => {
        if (e.protocol) attempts.push(e.protocol);
      });
    } finally {
      process.env.PATH = originalPath;
    }
    console.log(
      "已有 Gemini 自动修复并通过真实客户端验证，耗时 " + Math.round(performance.now() - started) + "ms",
    );
    assert.deepEqual(attempts, ["gemini", "openai-responses", "openai-completions"]);
    assert.equal(recovered.bridge.protocol, "openai-completions");
    assert.ok(paths.includes("/v1/responses") && paths.includes("/v1/chat/completions"));
    await validateLaunch(ctx, recovered);
    const route = join(root, "gemini-routes", recovered.bridge.id, "route.json");
    const raw = await readFile(route, "utf8");
    assert.ok(!raw.includes(key));
    await rm(route);
    await stopWorker(recovered.bridge.port);
    await assert.rejects(validateLaunch(ctx, recovered));
    await writeFile(route, raw);
    const normalDir = await mkdtemp(join(privateHome, "normal-work-"));
    await writeFile(
      join(privateHome, ".gemini/trustedFolders.json"),
      JSON.stringify({ [normalDir]: "TRUST_FOLDER" }),
    );
    const normalArgs = ["-p", "Reply with only OK-deadbeef", "--output-format", "json"];
    const cold = windows
      ? await execute(
          join(process.env.SystemRoot, "System32/cmd.exe"),
          ["/d", "/c", "gemini.cmd", ...normalArgs],
          { cwd: normalDir, env: { ...clientEnvironment(), PATH: fixturePath } },
        )
      : await execute(shim, normalArgs, { cwd: normalDir });
    assert.equal(cold.code, 0, (cold.stderr + " " + cold.stdout).replaceAll(key, "[fixture]").slice(-1800));
    assert.equal(JSON.parse(cold.stdout).response, "OK-deadbeef");
    assert.equal(paths.at(-1), "/v1/chat/completions");
    await removeBinding(recovered);
    async function verifyAgain() {
      const staging = await drafts(ctx, root);
      await Promise.all(staging.info.drafts.map((path, i) => writeFile(path, nativeTexts[i])));
      attempts.length = 0;
      return verifyClient(
        { ...ctx },
        staging,
        { program, script },
        undefined,
        (e) => attempts.push(e.protocol),
      );
    }
    responsesAvailable = true;
    const repaired = await verifyAgain();
    assert.deepEqual(attempts, ["gemini", "openai-responses"]);
    // 已验证的连接继续可用，所有新尝试均失败时恢复其凭据、用户钩子和路由。
    const oldSettings = await readFile(settings, "utf8");
    const marker = join(root, "gemini-pi-binding.json");
    const oldMarker = await readFile(marker, "utf8");
    responsesAvailable = chatAvailable = false;
    await assert.rejects(verifyAgain(), /geminiRecoveryFailed/);
    assert.deepEqual(attempts, ["openai-responses", "openai-completions", "gemini"]);
    assert.equal(await readFile(settings, "utf8"), oldSettings);
    assert.equal(await readFile(marker, "utf8"), oldMarker);
    await validateLaunch(ctx, repaired);
    await removeBinding(repaired);
    nativeStatus = 401;
    await assert.rejects(verifyAgain(), /probeAuth/);
    assert.deepEqual(attempts, ["gemini"]);
    assert.deepEqual(JSON.parse(await readFile(settings, "utf8")).hooks, userHooks);
  } finally {
    server.stop(true);
    process.env.GEMINI_CLI_HOME = process.env.HOME = process.env.USERPROFILE = previousHome;
  }
}
try {
  await checkCodex();
  await checkGemini();
  await checkAgyShells();
  await checkAntigravity();
  if (process.env.AGENT_INIT_TEST_PUBLIC_GEMINI === "1") await checkPublicGemini();
} finally {
  for (let i = 0; ; i++) {
    try {
      await rm(root, { recursive: true, force: true });
      break;
    } catch (err) {
      if (i === 25 || !["EPERM", "EBUSY", "ENOTEMPTY"].includes(err.code)) throw err;
      await delay(200);
    }
  }
}
