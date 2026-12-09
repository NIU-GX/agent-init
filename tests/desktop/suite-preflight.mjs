import { readFile } from 'node:fs/promises';
import { validateDesktopComponents } from '../../scripts/package-skills.mjs';
import { pathToFileURL } from 'node:url';
import { discoverPlatforms } from '../../src-tauri/resources/pi/setup/bootstrap.mjs';

const sources = [
  ['gpt', 'Codex', 'codex'],
  ['claude', 'Claude Code', 'claude'],
  ['gemini', 'Antigravity CLI', 'agy'],
];

// 服务端可以把发布清单里的制品换成自己的版本和下载源；说明文字和其余字段必须与本提交一致。
const serverOwned = target => {
  const {version, artifact, lifecycle, ...rest} = target;
  const {urls, sha256, ...artifactRest} = artifact ?? {};
  const {minimum, ...lifecycleRest} = lifecycle ?? {};
  return {...rest, ...(artifact && {artifact:artifactRest}), ...(lifecycle && {lifecycle:lifecycleRest})};
};

export function comparable(markdown) {
  const text = markdown.replaceAll('\r\n','\n').trim();
  const match = /^(.*## 发布清单\s*```json\n)(.*?)(\n```.*)$/s.exec(text);
  if (!match) return text;
  let manifest;
  try { manifest = JSON.parse(match[2]); } catch { return text; }
  validateDesktopComponents(manifest.components);
  for (const component of Object.values(manifest.components ?? {})) {
    if (Array.isArray(component?.targets)) component.targets = component.targets.map(serverOwned);
  }
  return JSON.stringify([match[1], manifest, match[3]]);
}

export async function verifyPublished(key, requireAll, request = fetch) {
  if (!key) throw Error('缺少 TOKEN_MATRIX_E2E_KEY');
  async function get(path) {
    const response = await request(`https://token-matrix.com/v1/${path}`, {
      headers: {Authorization:`Bearer ${key}`}, redirect:'error', signal:AbortSignal.timeout(30000),
    });
    if (path === 'setup/suite' && response.status === 404 && !requireAll) return null;
    if (!response.ok) throw Error(`${path} 返回 HTTP ${response.status}`);
    return response;
  }
  const catalog = discoverPlatforms((await (await get('models')).json()).data);
  const selected = sources.filter(([family, tool]) => catalog.some(group => group.family === family &&
    group.tools.some(name => name.toLowerCase() === tool.toLowerCase())));
  if (!selected.length || (requireAll && selected.length !== sources.length)) throw Error('Key 的授权渠道不足');
    const suite = await get('setup/suite');
    if (!suite) {
      console.error('线上 Skill 返回 404，继续通过已安装的应用验证随包 Skill 回退');
      return selected.map(([,,id]) => id);
    }
    const raw = await suite.text();
    let published = raw;
    if (raw.trimStart().startsWith('{')) {
      const value = JSON.parse(raw);
      published = value?.object === 'sub2api.setup_skill' && value.platform === 'suite' ? value.data : undefined;
    }
    const local = await readFile(new URL('../../skills/setup-suite/SKILL.md', import.meta.url), 'utf8');
    if (typeof published !== 'string' || comparable(local) !== comparable(published)) {
      throw Error('线上 Skill 与本提交不同');
    }
  return selected.map(([,,id]) => id);
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  const agents = await verifyPublished(process.env.TOKEN_MATRIX_E2E_KEY?.trim(), process.env.REQUIRE_ALL === 'true');
  console.log(agents.join(','));
}
