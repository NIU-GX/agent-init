// 在随包 Pi 的 Bun 运行时验证配置格式、客户端探针和移除凭据，使用隔离的用户目录。
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { mkdtemp, mkdir, writeFile, readFile, rm, rename, symlink, chmod, copyFile } from "node:fs/promises";
import { setTimeout as delay } from "node:timers/promises";
import { delimiter, join } from "node:path";
import { tmpdir } from "node:os";
import { fileURLToPath } from "node:url";
import {
  drafts,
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
  const text = `model = "fixture-model"
model_provider = "token_matrix"

[model_providers.token_matrix]
base_url = "https://token-matrix.com/v1"
wire_api = "responses"

[model_providers.token_matrix.auth]
command = ${JSON.stringify(helper)}
args = ["--client-credential","codex"]
`;
  assert.ok(!(await readFile(staged.info.drafts[0], "utf8")).includes("theme"));
  await writeFile(staged.info.drafts[0], text);
  let activated = false;
  const entry = await verifyClient(ctx, staged, { program: node, script }, undefined, async () => {
    activated = true;
  });
  assert.ok(activated);
  assert.equal(Bun.TOML.parse(await readFile(active, "utf8")).theme, "dark");
  await validateLaunch(ctx, entry);
  await writeFile(active, text.replace("fixture-model", "another-model"));
  await assert.rejects(validateLaunch(ctx, entry), /configConflict/);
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
  const entry = await verifyClient(ctx, staged, { program: node, script }, undefined, () =>
    assert.fail("意外使用桌面凭据助手"),
  );
  assert.equal(entry.model, model);
  const settings = join(profile, ".gemini/settings.json"),
    vault = join(profile, ".gemini/fixture-vault.json");
  assert.ok((await readFile(vault, "utf8")).includes(key));
  const remove = fileURLToPath(new URL("../../src-tauri/resources/pi/setup/remove-key.mjs", import.meta.url));
  execFileSync(process.execPath, [remove, root], { env: { ...process.env, BUN_BE_BUN: "1" } });
  assert.deepEqual(JSON.parse(await readFile(vault, "utf8")), {});
  assert.equal(JSON.parse(await readFile(settings, "utf8")).security.auth.selectedType, undefined);
}
async function checkPublicGemini() {
  const manifest = await Bun.file(new URL("../../skills/setup-gemini/manifest.json", import.meta.url)).json();
  const os = { win32: "windows", darwin: "macos", linux: "linux" }[process.platform];
  const ctx = context("gemini", "gemini");
  ctx.target = manifest.targets.find((t) => t.os === os && t.arch === process.arch);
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
    const entry = await verifyClient(ctx, stage, { program, script }, undefined, () => assert.fail());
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
        () => assert.fail(),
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
