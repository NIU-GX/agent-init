import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { test } from "node:test";

const skill = await readFile(new URL("../skills/setup-gemini/SKILL.md", import.meta.url), "utf8");

test("agy 安装优先复用摘要缓存并清理失败下载", () => {
  assert.match(skill, /root\/artifacts\/<artifact\.sha256>/);
  assert.match(skill, /摘要校验[\s\S]*?直接复用并进入 install 阶段/);
  assert.match(skill, /\$ProgressPreference = 'SilentlyContinue'/);
  assert.match(skill, /删除本次 `\.partial` 文件/);
  assert.match(skill, /立即通过 `setup_failure` 报告 `network`/);
});
