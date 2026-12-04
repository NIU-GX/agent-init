import { createHash } from "node:crypto";
import { createReadStream } from "node:fs";
import { lstat, mkdtemp, readFile, readdir, realpath, rm } from "node:fs/promises";
import { basename, delimiter, dirname, isAbsolute, join, relative, resolve } from "node:path";
import { tmpdir } from "node:os";
import { artifactChecksum, digest, execute, fetchArtifact } from "./setup-runtime.mjs";

const windows = process.platform === "win32";
const names = { claude: "@anthropic-ai/claude-code", codex: "@openai/codex", gemini: "@google/gemini-cli" };
async function onPath(file, name) {
  for (const dir of (process.env.PATH || "").split(delimiter).filter(isAbsolute)) {
    if ((await realpath(join(dir, name)).catch(() => null)) === file) return true;
  }
  return false;
}

export async function locateAgy(path, managedDirectory) {
  const programs = new Set();
  for (const dir of new Set(path.split(delimiter).filter(isAbsolute))) {
    for (const name of windows ? ["agy.exe", "agy.cmd", "agy.bat", "agy.ps1", "agy.com"] : ["agy"]) {
      const entry = await realpath(join(dir, name)).catch(error => {
        if (!["ENOENT", "ENOTDIR"].includes(error.code)) throw Error("discoveryFailed");
        return null;
      });
      if (!entry) continue;
      if (windows && name !== "agy.exe") return null;
      programs.add(entry);
    }
  }
  if (!programs.size && managedDirectory) {
    // 桌面进程可能在安装 agy 并更新用户 PATH 之前就已经启动。
    return realpath(join(managedDirectory, windows ? "agy.exe" : "agy")).catch(error => {
      if (["ENOENT", "ENOTDIR"].includes(error.code)) return null;
      throw Error("discoveryFailed");
    });
  }
  return programs.size === 1 ? [...programs][0] : null;
}
async function checkedFile(file, artifact, cache, signal) {
  if (!artifact) throw Error("unknownSource");
  if (artifact.install.operation === "copyExecutable") {
    const { algorithm, expected } = artifactChecksum(artifact);
    if ((await digest(file, algorithm)) !== expected) throw Error("unknownSource");
    return;
  }
  if (artifact.install.operation !== "extractExecutable") throw Error("invalidManifest");
  await withArchive(artifact, cache, signal, async (root) => {
    if ((await digest(join(root, artifact.install.member))) !== (await digest(file)))
      throw Error("installedModified");
  });
}
async function withArchive(record, cache, signal, inspect) {
  const archive = await fetchArtifact(record, cache, signal, () => {});
  const temp = await mkdtemp(join(tmpdir(), "setup-identity-"));
  try {
    const args = ["-xf", archive, "-C", temp];
    if (record.install.operation === "extractExecutable") {
      const member = record.install.member;
      if (
        !member ||
        member.startsWith("-") ||
        member.split(/[\\/]/).some((s) => !s || s === ".." || s === ".") ||
        isAbsolute(member)
      )
        throw Error("archive");
      args.push(member);
    }
    const tar = windows ? join(process.env.SystemRoot, "System32/tar.exe") : "/usr/bin/tar";
    if ((await execute(tar, args, { signal })).code !== 0) throw Error("archive");
    await inspect(temp);
  } finally {
    await rm(temp, { recursive: true, force: true });
  }
}
async function treeDigest(root) {
  const hash = createHash("sha256");
  async function visit(dir) {
    for (const name of (await readdir(dir)).sort()) {
      const file = join(dir, name),
        info = await lstat(file);
      if (info.isDirectory()) {
        await visit(file);
        continue;
      }
      if (!info.isFile()) throw Error("installedModified");
      hash.update(relative(root, file)).update("\0").update(String(info.size)).update("\0");
      for await (const chunk of createReadStream(file)) hash.update(chunk);
    }
  }
  await visit(root);
  return hash.digest("hex");
}

// 全局 npm 实例必须由原前缀的包管理器登记，且普通命令指向同一入口。
async function npmRegistered(platform, root, script, node, signal) {
  const name = names[platform];
  const modules = dirname(dirname(root));
  if (basename(modules) !== "node_modules") return false;
  const prefix = windows ? dirname(modules) : dirname(dirname(modules));
  const bin = windows ? prefix : join(prefix, "bin");
  if ((await realpath(join(modules, name)).catch(() => null)) !== root) return false;
  if (windows) {
    const shim = await readFile(join(bin, platform + ".cmd"), "utf8").catch(() => "");
    if (
      !shim
        .replaceAll("\\", "/")
        .includes("node_modules/" + name + "/" + relative(root, script).replaceAll("\\", "/"))
    )
      return false;
  } else if ((await realpath(join(bin, platform)).catch(() => null)) !== script) return false;
  const local = dirname(node);
  const locations = [
    join(modules, "npm/bin/npm-cli.js"),
    join(local, "node_modules/npm/bin/npm-cli.js"),
    join(local, "../lib/node_modules/npm/bin/npm-cli.js"),
    "/usr/share/nodejs/npm/bin/npm-cli.js",
  ];
  for (const cli of locations) {
    if (!(await lstat(cli).catch(() => null))) continue;
    const out = await execute(
      node,
      [cli, "ls", "--global", "--prefix", prefix, "--depth=0", "--long", "--json", name],
      { signal, timeout: 20000 },
    );
    if (out.code !== 0) continue;
    const pkg = JSON.parse(out.stdout).dependencies?.[name];
    return (
      pkg &&
      !pkg.link &&
      !pkg.overridden &&
      (!pkg.resolved || pkg.resolved.startsWith("https://registry.npmjs.org/" + name + "/-/")) &&
      (await realpath(pkg.path)) === root
    );
  }
  return false;
}
async function desktopEntry(ctx, program, signal) {
  const id = ctx.target.lifecycle?.desktop;
  if (!id) throw Error("desktopAdapterMissing");
  if (process.platform === "linux") {
    if (!(await onPath(program, "flatpak")) || id.application !== id.package) throw Error("unknownSource");
    const matches = [];
    for (const scope of ["--user", "--system"]) {
      const list = await execute(program, ["list", scope, "--app", "--columns=application,origin,version"], {
        signal,
      });
      if (list.code !== 0) throw Error("discoveryFailed");
      for (const line of list.stdout.split(/\r?\n/)) {
        const [app, origin, version] = line.split("\t").map((s) => s.trim());
        if (app === id.application) matches.push({ scope, origin, version });
      }
    }
    if (matches.length !== 1 || matches[0].origin !== id.publisher) throw Error("unknownSource");
    return {
      args: ["run", matches[0].scope, "--command=" + id.executable, id.application],
      version: matches[0].version,
    };
  }
  if (basename(program).toLowerCase() !== basename(id.executable).toLowerCase()) throw Error("unknownSource");
  if (windows) {
    const quote = (v) => "'" + v.replaceAll("'", "''") + "'";
    const source = ctx.target.lifecycle.channels[0];
    const query =
      source === "msstore"
        ? "$rows=@(Get-AppxPackage | Where-Object PackageFamilyName -eq " + quote(id.application) + ");"
        : "$rows=@(foreach($h in 'HKCU:','HKLM:'){foreach($k in 'SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Uninstall','SOFTWARE\\WOW6432Node\\Microsoft\\Windows\\CurrentVersion\\Uninstall'){$p=Join-Path (Join-Path $h $k) " +
          quote(id.application) +
          "; if(Test-Path -LiteralPath $p){Get-ItemProperty -LiteralPath $p}}});";
    const check =
      query +
      "if($rows.Count -ne 1 -or $rows[0].Publisher -ne " +
      quote(id.publisher) +
      " -or (Join-Path $rows[0].InstallLocation " +
      quote(
        ctx.target.product === "codex-desktop" && source === "msstore"
          ? join("app", basename(id.executable))
          : id.executable,
      ) +
      ") -ne " +
      quote(program) +
      "){exit 1};" +
      (source === "msstore"
        ? "$rows[0].Version.ToString()"
        : "$s=Get-AuthenticodeSignature -LiteralPath " +
          quote(program) +
          ";if($s.Status -ne 'Valid' -or $s.SignerCertificate.GetNameInfo('SimpleName',$false) -ne " +
          quote(id.publisher) +
          "){exit 1};(Get-Item -LiteralPath " +
          quote(program) +
          ").VersionInfo.ProductVersion");
    const result = await execute(
      join(process.env.SystemRoot, "System32/WindowsPowerShell/v1.0/powershell.exe"),
      ["-NoProfile", "-NonInteractive", "-Command", check],
      { signal },
    );
    if (result.code !== 0) throw Error("unknownSource");
    return { args: [], version: result.stdout.trim().replace(/^(\d+\.\d+\.\d+)\.0$/, "$1") };
  }
  const bundle = dirname(dirname(dirname(program)));
  if (!bundle.endsWith(".app") || !/^[A-Za-z0-9]+$/.test(id.publisher)) throw Error("unknownSource");
  const field = async (key) => {
    const out = await execute(
      "/usr/bin/plutil",
      ["-extract", key, "raw", "-o", "-", join(bundle, "Contents/Info.plist")],
      { signal },
    );
    if (out.code !== 0) throw Error("unknownSource");
    return out.stdout.trim();
  };
  if (
    (await field("CFBundleIdentifier")) !== id.application ||
    (await field("CFBundleExecutable")) !== id.executable ||
    (
      await execute(
        "/usr/bin/codesign",
        [
          "--verify",
          "--strict",
          "-R",
          '=anchor apple generic and certificate leaf[subject.OU] = "' + id.publisher + '"',
          bundle,
        ],
        { signal },
      )
    ).code !== 0
  )
    throw Error("unknownSource");
  return { args: [], version: await field("CFBundleShortVersionString") };
}

async function nativeNpmClient(ctx, program, signal) {
  if (ctx.platform !== "claude" || !ctx.target.lifecycle?.channels.includes("npm")) return false;
  const pkgRoot = dirname(dirname(program));
  const raw = await readFile(join(pkgRoot, "package.json"), "utf8").catch(() => null);
  if (!raw) return false;
  const pkg = JSON.parse(raw);
  const bin = typeof pkg.bin === "string" ? pkg.bin : pkg.bin?.claude;
  if (pkg.name !== names.claude || !bin || (await realpath(resolve(pkgRoot, bin))) !== program) return false;
  const nodeName = windows ? "node.exe" : "node";
  for (const dir of (process.env.PATH || "").split(delimiter).filter(isAbsolute)) {
    const node = await realpath(join(dir, nodeName)).catch(() => null);
    if (node && (await npmRegistered("claude", pkgRoot, program, node, signal))) return true;
  }
  return false;
}

// 调用方先核验桌面包身份，program 是已解析的 GUI 绝对路径。
export async function codexDesktopProbe(program, os = process.platform) {
  const resources = join(dirname(dirname(program)), "Resources");
  const candidates = os === "win32"
    ? [join(dirname(program), "resources", "codex.exe")]
    : [
        join(resources, "codex-cli", "CodexCLI.app", "Contents", "MacOS", "codex"),
        join(resources, "codex"),
      ];
  for (const packaged of candidates) {
    const info = await lstat(packaged).catch((error) => {
      if (error.code === "ENOENT") return null;
      throw error;
    });
    if (!info) continue;
    if (!info.isFile()) throw Error("unknownSource");
    const probe = await realpath(packaged);
    if (relative(packaged, probe) !== "") throw Error("unknownSource");
    return { probe, probeHash: await digest(probe) };
  }
  throw Error("desktopAdapterMissing");
}

// 独立原生程序按实际版本的官方制品验证；启动时可复用上次验收的同一文件摘要。
async function claudeNative(ctx, program, version, pinned, signal) {
  const hash = await digest(program);
  if (pinned?.version && pinned.hashes[0] === hash) return { version: pinned.version, hashes: [hash] };
  const { algorithm, expected } = artifactChecksum(ctx.target.artifact);
  if ((algorithm === "sha256" ? hash : await digest(program, algorithm)) === expected)
    return { hashes: [hash] };
  if (!version) throw Error("clientVersionRequired");
  if (!/^\d+\.\d+\.\d+$/.test(version)) throw Error("versionMismatch");
  const minimum = ctx.target.lifecycle?.minimum ?? ctx.target.version;
  if (version.localeCompare(minimum, "en", { numeric: true }) < 0) throw Error("versionMismatch");
  const url = "https://storage.googleapis.com/claude-code-dist-86c565f3-f756-42ad-8dfa-d59b1c096819/claude-code-releases/" + version + "/manifest.json";
  const timeout = AbortSignal.timeout(15000);
  let release;
  try {
    const res = await fetch(url, { redirect: "error", signal: signal ? AbortSignal.any([signal, timeout]) : timeout });
    if (res.status === 404) throw Error("unknownSource");
    if (!res.ok) throw Error("network");
    release = await res.json();
  } catch (error) {
    signal?.throwIfAborted();
    throw Error(error.message === "unknownSource" ? "unknownSource" : "network");
  }
  const platform = process.platform + "-" + process.arch;
  const builds = [release.platforms?.[platform]];
  if (process.platform === "linux") builds.push(release.platforms?.[platform + "-musl"]);
  if (release.version !== version || !builds.some(build => build?.checksum === hash)) throw Error("unknownSource");
  return { version, hashes: [hash] };
}

// agy 会在原路径自行更新。版本目录和旧文件的摘要不能证明新文件的身份。
async function agyNative(ctx, program, cache, signal, pinned) {
  const hash = await digest(program);
  if (pinned) {
    if (pinned.hashes[0] !== hash) throw Error("instanceChanged");
    if (pinned.version) return { version: pinned.version, hashes: [hash] };
    await checkedFile(program, ctx.target.artifact, cache, signal);
    return { hashes: [hash] };
  }
  try {
    await checkedFile(program, ctx.target.artifact, cache, signal);
    return { hashes: [hash] }; // 保持旧安装记录的格式，verifyClient 将检测实际版本。
  } catch (error) {
    if (!["installedModified", "unknownSource"].includes(error.message)) throw error;
  }

  const os = windows ? "windows" : process.platform;
  const arch = { x64: "amd64", arm64: "arm64" }[process.arch];
  if (!arch || !["windows", "darwin", "linux"].includes(os)) throw Error("invalidManifest");
  const endpoint = "https://antigravity-cli-auto-updater-974169037036.us-central1.run.app/manifests/" + os + "_" + arch + ".json";
  const timeout = AbortSignal.timeout(15000);
  let release;
  try {
    const response = await fetch(endpoint, { redirect: "error", signal: signal ? AbortSignal.any([signal, timeout]) : timeout });
    if (!response.ok) throw Error("network");
    release = await response.json();
  } catch {
    signal?.throwIfAborted();
    throw Error("network");
  }
  if (!/^\d+\.\d+\.\d+$/.test(release?.version) || !/^[a-f0-9]{128}$/.test(release.sha512) ||
      !release.url?.startsWith("https://storage.googleapis.com/antigravity-public/antigravity-cli/" + release.version + "-"))
    throw Error("invalidManifest");
  const stable = {
    urls: [release.url], redirectOrigins: [], sha512: release.sha512,
    install: windows ? { operation: "copyExecutable" } : { operation: "extractExecutable", member: "antigravity" },
  };
  await checkedFile(program, stable, cache, signal);
  const minimum = ctx.target.lifecycle?.minimum ?? ctx.target.version;
  if (release.version.localeCompare(minimum, "en", { numeric: true }) < 0) throw Error("versionMismatch");
  return { version: release.version, hashes: [hash] };
}

export async function identify(ctx, program, script, signal, version, pinned) {
  if (![program, ...(script ? [script] : [])].every(isAbsolute)) throw Error("clientEntry");
  program = await realpath(program);
  if (script) script = await realpath(script);
  const cache = join(ctx.root, "artifacts");
  let desktop = {};
  if (ctx.target.kind === "desktop") {
    if (script) throw Error("unknownSource");
    desktop = await desktopEntry(ctx, program, signal);
    if (ctx.target.product === "codex-desktop" && process.platform !== "linux") {
      Object.assign(desktop, await codexDesktopProbe(program));
    } else if (ctx.target.product === "codex-desktop") {
      desktop.probeArgs = ["run", desktop.args[1], "--command=codex", ctx.target.lifecycle.desktop.application];
    }
  } else if (script) {
    if (ctx.platform === "antigravity") throw Error("unknownSource");
    const nodeName = windows ? "node.exe" : "node";
    if (basename(program).toLowerCase() !== nodeName) throw Error("unknownSource");
    if (!(await onPath(program, nodeName)))
      await checkedFile(program, ctx.target.runtimes?.find((r) => r.id === "node")?.artifact, cache, signal);
    let root = dirname(script);
    while (!(await lstat(join(root, "package.json")).catch(() => null))) {
      if (root === dirname(root)) throw Error("unknownSource");
      root = dirname(root);
    }
    const pkg = JSON.parse(await readFile(join(root, "package.json"), "utf8"));
    const bin = typeof pkg.bin === "string" ? pkg.bin : pkg.bin?.[ctx.platform];
    if (pkg.name !== names[ctx.platform] || !bin || (await realpath(resolve(root, bin))) !== script)
      throw Error("unknownSource");
    if (!(await npmRegistered(ctx.platform, root, script, program, signal))) {
      if (ctx.target.artifact?.install.operation !== "extractPackage") throw Error("unknownSource");
      await withArchive(ctx.target.artifact, cache, signal, async (tmp) => {
        if ((await treeDigest(join(tmp, "package"))) !== (await treeDigest(root)))
          throw Error("installedModified");
      });
    }
  } else if (!(await nativeNpmClient(ctx, program, signal))) {
    if (ctx.platform === "antigravity" && ctx.target.product === "antigravity-cli") {
      const identity = await agyNative(ctx, program, cache, signal, pinned);
      return { program, script: null, desktop: false, ...identity };
    }
    if (ctx.target.product === "claude-code" && ctx.target.artifact?.install?.operation === "copyExecutable") {
      const identity = await claudeNative(ctx, program, version, pinned, signal);
      return { program, script: null, desktop: false, ...identity };
    }
    await checkedFile(program, ctx.target.artifact, cache, signal);
  }
  const files = [program, ...(script ? [script] : [])];
  return {
    program,
    script: script || null,
    desktop: ctx.target.kind === "desktop",
    ...desktop,
    hashes: await Promise.all(files.map((file) => digest(file))),
  };
}
