import { createPublicKey } from 'node:crypto';
import { appendFileSync, readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';

const { GITHUB_EVENT_NAME, GITHUB_REF_TYPE, GITHUB_REF_NAME, GITHUB_ENV, RUNNER_TEMP } = process.env;
const indexUrl = process.env.SKILL_INDEX_URL?.trim();
const publicKey = process.env.SKILL_PUBLIC_KEY_PEM?.trim();
const release = GITHUB_EVENT_NAME === 'push' && GITHUB_REF_TYPE === 'tag';

if (release) {
  const { version } = JSON.parse(readFileSync('src-tauri/tauri.conf.json', 'utf8'));
  if (GITHUB_REF_NAME !== 'v' + version) {
    throw new Error('发布标签必须匹配桌面版本 v' + version);
  }
}

if (!indexUrl && !publicKey) {
  console.log('安装向导将使用随包 Skill。');
} else {
  if (!indexUrl || !publicKey) {
    throw new Error('请在仓库 Actions Variables 中同时设置 SKILL_INDEX_URL 和 SKILL_PUBLIC_KEY_PEM');
  }
  const url = URL.canParse(indexUrl) ? new URL(indexUrl) : null;
  if (!url || url.protocol !== 'https:' || url.username || url.password || url.hash || /[\r\n]/.test(indexUrl)) {
    throw new Error('SKILL_INDEX_URL 需要无凭据、无片段的 HTTPS 地址');
  }
  if (!publicKey.startsWith('-----BEGIN PUBLIC KEY-----')) {
    throw new Error('SKILL_PUBLIC_KEY_PEM 需要 PEM 格式的 Ed25519 公钥');
  }
  const key = createPublicKey(publicKey);
  if (key.asymmetricKeyType !== 'ed25519') throw new Error('Skill 公钥必须为 Ed25519');
  const path = join(RUNNER_TEMP, 'skill-public-key.pem');
  writeFileSync(path, key.export({ type: 'spki', format: 'pem' }));
  appendFileSync(GITHUB_ENV, `SKILL_INDEX_URL=${url.href}\nSKILL_PUBLIC_KEY_FILE=${path}\n`);
}
