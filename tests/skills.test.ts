import { spawnSync } from "node:child_process";
import { strict as assert } from "node:assert";
import { createHash, generateKeyPairSync, verify } from "node:crypto";
import { mkdtemp, readFile, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import test from "node:test";
import { packageSkills, readBundles, validateManifest } from "../scripts/package-skills.mjs";

const artifact = {
  urls: ["https://primary.example/app", "https://backup.example/app"],
  redirectOrigins: ["https://cdn.example"],
  sha256: "4".repeat(64),
  install: { operation: "copyExecutable" },
};

test("平台目标按系统和架构绑定，拒绝多余参数或跨工具操作", async () => {
  const bundles = await readBundles();
  for (const { manifest } of bundles) {
    for (const os of ["windows", "macos", "linux"]) {
      for (const kind of ["cli", "desktop"]) {
        const target = {
          os, kind, arch: "x64", product: manifest.platform, version: "1.2.0",
          adapter: manifest.platform + "-" + kind + "-fixture",
          connection: { baseUrl: "https://token-matrix.com", protocol: "fixture" },
          artifact, runtimes: [{ id: "fixture-runtime", version: "1.0.0", artifact }],
        };
        const valid = { ...manifest, targets: [target] };
        validateManifest(valid, manifest.name);
        const channel = kind === 'cli' ? 'npm' : { windows: 'winget', macos: 'homebrew', linux: 'flatpak' }[os];
        const policy = { minimum: '1.1.0', maximum: '1.10.0', channels: [channel], ...(kind === 'desktop' &&
          { desktop: { package: 'vendor.app', publisher: 'Vendor', application: 'vendor.app', executable: 'App' } }) };
        const withPolicy = lifecycle => ({ ...manifest, targets: [{ ...target, lifecycle }] });
        validateManifest(withPolicy(policy), manifest.name);
        for (const invalid of [{...policy, minimum:'2.0.0'}, {...policy, channels:['shell']}, {...policy, channels:[]}])
          assert.throws(() => validateManifest(withPolicy(invalid), manifest.name));
        for (const bad of [
          { ...valid, schemaVersion: 7 }, { ...valid, version: "../other" },
          { ...valid, steps: [...valid.steps, "shell"] }, { ...valid, targets: [target, target] },
          { ...valid, targets: [{ ...target, path: "../other" }] },
          { ...valid, targets: [{ ...target, models: ["a*b"] }] },
          { ...valid, targets: [{ ...target, adapter: "another-cli-fixture" }] },
          { ...valid, targets: [{ ...target, connection: { ...target.connection, baseUrl: artifact.urls[0] } }] },
          { ...valid, targets: [{ ...target, artifact: { ...artifact, sha256: "" } }] },
          { ...valid, targets: [{ ...target, artifact: { ...artifact, install: { operation: "extractExecutable", member: "../outside" } } }] },
          { ...valid, targets: [{ ...target, artifact: { ...artifact, install: { operation: "shell" } } }] },
        ]) assert.throws(() => validateManifest(bad, manifest.name));
        assert.throws(() => validateManifest(valid, "../another-platform"));
      }
    }
  }
});

test("签名目录绑定实际包字节，受损的索引或包无法通过校验", async () => {
  const { publicKey, privateKey } = generateKeyPairSync("ed25519");
  const bundles = await readBundles();
  const platforms = bundles.map(({ manifest }) => manifest.platform);
  for (const platform of ["codex", "claude", "gemini"]) assert.ok(platforms.includes(platform));
  const temp = await mkdtemp(join(tmpdir(), "setup-skill-test-"));
  const output = join(temp, "release");
  try {
    await assert.rejects(packageSkills(bundles, { output, revision: 1, minHostVersion: '0.1.1', privateKey }), /0\.1\.4/);
    await packageSkills(bundles, {
      output, revision: 1, minHostVersion: "1.0.0",
      privateKey: privateKey.export({ format: "pem", type: "pkcs8" }),
    });
    const envelope = JSON.parse(await readFile(join(output, "index.json"), "utf8"));
    const payload = Buffer.from(envelope.payload, "base64");
    const signature = Buffer.from(envelope.signature, "base64");
    assert.ok(verify(null, payload, publicKey, signature));
    const index = JSON.parse(payload.toString("utf8"));
    for (const entry of index.skills) {
      const bytes = await readFile(join(output, entry.path));
      assert.equal(createHash("sha256").update(bytes).digest("hex"), entry.sha256);
      const bundle = JSON.parse(bytes.toString("utf8"));
      assert.equal(bundle.manifest.version, entry.version);
      assert.deepEqual(bundle.manifest, bundles.find(({ manifest }) => manifest.name === entry.name).manifest);
      assert.equal(bundle.instructions, (await readFile(join("skills", entry.name, "SKILL.md"), "utf8")).replaceAll("\r\n","\n"));
      bytes[0] ^= 1;
      assert.notEqual(createHash("sha256").update(bytes).digest("hex"), entry.sha256);
    }
    payload[0] ^= 1;
    assert.equal(verify(null, payload, publicKey, signature), false);
  } finally {
    await rm(temp, { recursive: true, force: true });
  }
});

test("打包可选用随包 Skill 或签名服务器，标签发布使用同一规则", async () => {
  const dir = await mkdtemp(join(tmpdir(), "bundle-skills-"));
  const envFile = join(dir, "github-env");
  const { version } = JSON.parse(await readFile("src-tauri/tauri.conf.json", "utf8"));
  const { publicKey } = generateKeyPairSync("ed25519");
  const pem = publicKey.export({ type: "spki", format: "pem" }).toString();
  const url = "https://example.invalid/skills/index.json";
  function configure(event: string, index: string, key: string) {
    return spawnSync(process.execPath, [".github/scripts/configure-bundle.mjs"], {
      encoding: "utf8",
      env: {
        ...process.env, RUNNER_TEMP: dir, GITHUB_ENV: envFile, GITHUB_EVENT_NAME: event,
        GITHUB_REF_TYPE: "tag", GITHUB_REF_NAME: "v" + version,
        SKILL_INDEX_URL: index, SKILL_PUBLIC_KEY_PEM: key,
      },
    });
  }
  try {
    for (const event of ["workflow_dispatch", "push"]) {
      const empty = configure(event, " ", "");
      assert.equal(empty.status, 0, empty.stderr);
      assert.match(empty.stdout, /随包 Skill/);
    }
    for (const [index, key] of [[url, ""], ["", pem], ["SKILL_INDEX_URL", pem], [url, "SKILL_PUBLIC_KEY_PEM"]]) {
      assert.notEqual(configure("push", index, key).status, 0);
    }
    await assert.rejects(readFile(envFile), { code: "ENOENT" });
    const remote = configure("push", url, pem);
    assert.equal(remote.status, 0, remote.stderr);
    const keyPath = join(dir, "skill-public-key.pem");
    assert.equal(await readFile(keyPath, "utf8"), pem);
    assert.equal(await readFile(envFile, "utf8"), `SKILL_INDEX_URL=${url}\nSKILL_PUBLIC_KEY_FILE=${keyPath}\n`);
  } finally {
    await rm(dir, { recursive: true, force: true });
  }
});
