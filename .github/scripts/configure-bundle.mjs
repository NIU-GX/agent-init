import { createPublicKey } from 'node:crypto';
import { appendFileSync, readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';

const { GITHUB_EVENT_NAME, GITHUB_REF_TYPE, GITHUB_REF_NAME, GITHUB_ENV, RUNNER_TEMP,
  SKILL_INDEX_URL, SKILL_PUBLIC_KEY_PEM } = process.env;
const release = GITHUB_EVENT_NAME === 'push' && GITHUB_REF_TYPE === 'tag';

if (release) {
  const { version } = JSON.parse(readFileSync('src-tauri/tauri.conf.json', 'utf8'));
  if (GITHUB_REF_NAME !== 'v' + version) {
    throw new Error('发布标签必须匹配桌面版本 v' + version);
  }
}

if (!release && !SKILL_INDEX_URL && !SKILL_PUBLIC_KEY_PEM) {
  console.log('正在构建试装包，自动安装向导需要配置 Skill 来源后重新打包。');
} else {
  if (!SKILL_INDEX_URL || !SKILL_PUBLIC_KEY_PEM) {
    throw new Error('请在仓库 Actions Variables 中同时设置 SKILL_INDEX_URL 和 SKILL_PUBLIC_KEY_PEM');
  }
  const url = new URL(SKILL_INDEX_URL);
  if (url.protocol !== 'https:' || url.username || url.password || url.hash || /[\r\n]/.test(SKILL_INDEX_URL)) {
    throw new Error('Skill 索引需要无凭据、无片段的 HTTPS 地址');
  }
  if (!SKILL_PUBLIC_KEY_PEM.trim().startsWith('-----BEGIN PUBLIC KEY-----')) {
    throw new Error('SKILL_PUBLIC_KEY_PEM 需要 PEM 格式的 Ed25519 公钥');
  }
  const key = createPublicKey(SKILL_PUBLIC_KEY_PEM);
  if (key.asymmetricKeyType !== 'ed25519') throw new Error('Skill 公钥必须为 Ed25519');
  const path = join(RUNNER_TEMP, 'skill-public-key.pem');
  writeFileSync(path, key.export({ type: 'spki', format: 'pem' }));
  appendFileSync(GITHUB_ENV, `SKILL_INDEX_URL=${url.href}\nSKILL_PUBLIC_KEY_FILE=${path}\n`);
}
