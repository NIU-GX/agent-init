import { strict as assert } from "node:assert";
import { createHash, generateKeyPairSync, verify } from "node:crypto";
import test from "node:test";
import { createSkillIndex, readBundles, validateManifest } from "../scripts/package-skills.mjs";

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
      for (const kind of manifest.platform === "gemini" ? ["cli"] : ["cli", "desktop"]) {
        const client = manifest.platform === "gemini" ? "antigravity" : manifest.platform;
        const target = {
          os, kind, arch: "x64", product: manifest.platform === "gemini" ? "antigravity-cli" : manifest.platform, version: "1.2.0",
          adapter: client + "-" + kind + "-fixture",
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

test("离线预览目录的测试签名和包摘要可校验", async () => {
  const { publicKey, privateKey } = generateKeyPairSync("ed25519");
  const bundles = await readBundles();
  const envelope = createSkillIndex(bundles, {
    revision: 1, minHostVersion: "1.0.0",
    privateKey: privateKey.export({ format: "pem", type: "pkcs8" }),
  });
  const payload = Buffer.from(envelope.payload, "base64");
  assert.ok(verify(null, payload, publicKey, Buffer.from(envelope.signature, "base64")));
  const index = JSON.parse(payload.toString());
  const codex = bundles.find(({ manifest }) => manifest.name === "setup-codex")!;
  assert.equal(codex.manifest.displayName, "Codex Desktop");
  assert.ok(codex.manifest.targets.length > 0);
  for (const target of codex.manifest.targets) {
    assert.equal(target.kind, "desktop");
    assert.equal(target.product, "codex-desktop");
    assert.equal(target.adapter, "codex-desktop-responses");
    assert.ok(target.lifecycle.desktop.executable);
  }
  const gemini = bundles.find(({ manifest }) => manifest.platform === "gemini")!;
  assert.ok(gemini.manifest.targets.length > 0);
  for (const target of gemini.manifest.targets) {
    assert.equal(target.product, "antigravity-cli");
    assert.equal(target.kind, "cli");
  }
  for (const { manifest, bytes } of bundles) {
    const entry = index.skills.find(skill => skill.platform === manifest.platform);
    assert.equal(entry.sha256, createHash("sha256").update(bytes).digest("hex"));
    assert.deepEqual(JSON.parse(bytes.toString()).manifest, manifest);
  }
});
