import { createHash, createPrivateKey, sign } from 'node:crypto';
import { lstat, readFile } from 'node:fs/promises';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';

const sourceRoot = fileURLToPath(new URL('../skills/', import.meta.url));
const steps = ['detect', 'download', 'install', 'configure', 'verify'];
const id = /^[a-z][a-z0-9]*(?:-[a-z0-9]+)*$/;
const version = /^(?:0|[1-9]\d*)\.(?:0|[1-9]\d*)\.(?:0|[1-9]\d*)$/;

function requireValue(condition, message) {
  if (!condition) throw new Error(message);
}

function fields(value, required, optional = []) {
  requireValue(value && typeof value === 'object' && !Array.isArray(value), '应提供 JSON 对象');
  for (const key of required) requireValue(Object.hasOwn(value, key), '缺少字段 ' + key);
  const allowed = new Set([...required, ...optional]);
  for (const key of Object.keys(value)) requireValue(allowed.has(key), '未知字段 ' + key);
}

function matches(value, expression) {
  return typeof value === 'string' && expression.test(value);
}

function httpsUrl(value) {
  requireValue(typeof value === 'string' && URL.canParse(value), '下载地址无效');
  const url = new URL(value);
  requireValue(url.protocol === 'https:' && !url.username && !url.password && !url.hash, '地址必须是无内嵌凭据的 HTTPS URL');
  return url;
}

function validateArtifact(artifact) {
  fields(artifact, ['urls', 'sha256', 'redirectOrigins', 'install']);
  {
    requireValue(artifact.install && typeof artifact.install === 'object', '需要制品安装动作');
    const { operation, member } = artifact.install;
    fields(artifact.install, operation === 'extractExecutable' ? ['operation', 'member'] : ['operation']);
    requireValue(['copyExecutable', 'extractExecutable', 'extractPackage'].includes(operation), '未知的制品安装动作');
    if (operation === 'extractExecutable') requireValue(typeof member === 'string' && member.length <= 255 &&
      member.split('/').every(segment => /^[a-zA-Z0-9][a-zA-Z0-9._-]*$/.test(segment)), '归档成员路径无效');
  }
  requireValue(Array.isArray(artifact.urls) && artifact.urls.length > 0, '需要主下载地址');
  artifact.urls.forEach(httpsUrl);
  requireValue(matches(artifact.sha256, /^[a-f0-9]{64}$/), '需要制品 SHA-256');
  requireValue(Array.isArray(artifact.redirectOrigins), 'redirectOrigins 应为数组');
  for (const origin of artifact.redirectOrigins) {
    requireValue(httpsUrl(origin).origin === origin, '重定向来源仅允许 HTTPS origin');
  }
}

export function validateManifest(manifest, directory) {
  fields(manifest, ['schemaVersion', 'name', 'version', 'platform', 'displayName', 'steps', 'targets']);
  requireValue([1, 2].includes(manifest.schemaVersion), '不支持的清单版本');
  requireValue(matches(manifest.platform, id) && manifest.name === 'setup-' + manifest.platform && directory === manifest.name, 'Skill、目录及平台标识不匹配');
  requireValue(matches(manifest.version, version), '需要三段式 Skill 版本');
  requireValue(typeof manifest.displayName === 'string' && manifest.displayName.trim() !== '', '缺少展示名称');
  requireValue(Array.isArray(manifest.steps) && manifest.steps.length === steps.length &&
    steps.every((step, i) => manifest.steps[i] === step), '未知安装动作或顺序错误');
  requireValue(Array.isArray(manifest.targets), 'targets 应为数组');

  const seen = new Set();
  for (const target of manifest.targets) {
    fields(target, ['os', 'arch', 'kind', 'product', 'version', 'adapter', 'connection'], ['artifact', 'runtimes', 'lifecycle']);
    requireValue(['windows', 'macos', 'linux'].includes(target.os) && ['x64', 'arm64'].includes(target.arch), '不支持的系统或架构');
    const binding = [target.os, target.arch, target.product, target.kind].join('/');
    requireValue(!seen.has(binding), '重复的产品安装目标 ' + binding);
    seen.add(binding);
    requireValue(['cli', 'desktop'].includes(target.kind) && matches(target.product, id), '目标产品或形态无效');
    requireValue(matches(target.version, /^[0-9][a-zA-Z0-9._+-]*$/), '必须指定产品版本');
    if (manifest.platform === 'gemini') requireValue(target.product === 'antigravity-cli' && target.kind === 'cli', 'Gemini 平台仅发布 Antigravity CLI');
    const client = manifest.platform === 'gemini' ? 'antigravity' : manifest.platform;
    requireValue(matches(target.adapter, id) && target.adapter.startsWith(client + '-' + target.kind + '-'), '适配器必须属于目标客户端和形态');
    if (target.lifecycle !== undefined) {
      const { minimum, maximum, channels, desktop } = target.lifecycle;
      fields(target.lifecycle, ['minimum', 'channels'], ['maximum', 'desktop']);
      const parts = value => value.split('.').map(BigInt);
      const less = (a, b) => {
        const right = parts(b);
        const left = parts(a);
        const i = left.findIndex((n, i) => n !== right[i]);
        return i >= 0 && left[i] < right[i];
      };
      requireValue([minimum, target.version].every(v => matches(v, version)) &&
        !less(target.version, minimum) && (maximum === undefined || (matches(maximum, version) && !less(maximum, target.version))), '发布版本须位于兼容范围内');
      const allowed = target.kind === 'desktop' ? { windows: ['winget', 'msstore'], macos: ['homebrew'], linux: ['flatpak'] }[target.os]
        : ['managed', 'npm', ...(['claude-code', 'antigravity-cli'].includes(target.product) ? ['native'] : [])];
      requireValue(Array.isArray(channels) && channels.length && new Set(channels).size === channels.length &&
        channels.every(c => allowed.includes(c)) && (target.kind !== 'desktop' || channels.length === 1), '安装渠道与发布目标不匹配');
      requireValue((target.kind === 'desktop') === (desktop !== undefined), '桌面目标需要应用标识');
      if (desktop !== undefined) {
        fields(desktop, ['package', 'publisher', 'application', 'executable'], ['configDirectory']);
        if (desktop.configDirectory !== undefined) requireValue(desktop.configDirectory.startsWith('.') && matches(desktop.configDirectory.slice(1), id), '桌面配置目录必须是用户目录下的单个产品目录');
        requireValue([desktop.package, desktop.application, desktop.executable].every(v =>
          matches(v, /^[A-Za-z0-9][A-Za-z0-9._ -]{0,159}$/) && !v.includes('..')) &&
          typeof desktop.publisher === 'string' && desktop.publisher.trim() && desktop.publisher.length <= 512 &&
          !/[\x00-\x1f]/.test(desktop.publisher), '桌面产品标识无效');
      }
    }
    fields(target.connection, ['baseUrl', 'protocol']);
    const gateway = httpsUrl(target.connection.baseUrl);
    requireValue(gateway.origin === 'https://token-matrix.com' && !gateway.search, '模型网关必须使用 Token Matrix 固定源');
    requireValue(matches(target.connection.protocol, id), '需要协议标识，由宿主适配器核验支持范围');
    if (target.artifact || target.kind !== 'desktop' || !target.lifecycle) validateArtifact(target.artifact);
    if (target.runtimes !== undefined) {
      requireValue(Array.isArray(target.runtimes), 'runtimes 应为数组');
      for (const runtime of target.runtimes) {
        fields(runtime, ['id', 'version', 'artifact']);
        requireValue(matches(runtime.id, id) && matches(runtime.version, version), '运行时标识或版本无效');
        validateArtifact(runtime.artifact);
      }
    }
  }
}

export function validateDesktopComponents(components) {
  for (const id of ['ccswitch', 'orca']) {
    const targets = components?.[id]?.targets;
    requireValue(Array.isArray(targets) && targets.length === 6, id + ' 需要六个安装目标');
    const seen = new Set();
    for (const {os, arch, version: release, format, artifact, lifecycle} of targets) {
      const formats = {windows: id === 'ccswitch' ? 'msi' : 'exe', macos: 'dmg', linux: 'AppImage'};
      const key = `${os}/${arch}`;
      requireValue(Object.hasOwn(formats, os) && format === formats[os] && ['x64', 'arm64'].includes(arch) && !seen.has(key), id + ' 安装目标无效');
      seen.add(key);
      requireValue(matches(release, version) && matches(lifecycle?.minimum, version) &&
        release.localeCompare(lifecycle.minimum, 'en', {numeric:true}) >= 0, id + ' 版本范围无效');
      requireValue(matches(artifact?.sha256, /^[a-f0-9]{64}$/) && Array.isArray(artifact.urls) && artifact.urls.length, id + ' 缺少下载地址或 SHA-256');
      artifact.urls.forEach(httpsUrl);
    }
  }
}

export function parseSkill(markdown) {
  const parts = markdown.split(/^## 发布清单\r?\n/m);
  const block = parts.length === 2 && /^```json\r?\n([\s\S]+)\r?\n```$/.exec(parts[1].trim());
  requireValue(block && parts[0].trim(), 'Skill 需要安装说明和一个 JSON 发布清单');
  return { manifest: JSON.parse(block[1]), instructions: parts[0] };
}

export async function readBundles(root = sourceRoot) {
  const bundles = [];
    const folder = join(root, 'setup-suite');
    requireValue((await lstat(folder)).isDirectory(), 'Skill 目录不能是链接');
    const file = join(folder, 'SKILL.md');
    requireValue((await lstat(file)).isFile(), '只接受普通文件 ' + file);
    const { manifest: suite, instructions } = parseSkill(await readFile(file, 'utf8'));
  // 旧预览协议按平台索引，从同一正文生成各组件的预览记录。
  validateDesktopComponents(suite.components);
  for (const platform of ['codex', 'claude', 'gemini']) {
    const manifest = suite.components[platform];
    const directory = manifest.name;
    // 旧版 Gemini 源文件同时包含已退役客户端，预览包只签入可选产品。
    if (directory === 'setup-gemini' && Array.isArray(manifest.targets)) {
      manifest.targets = manifest.targets.filter(target => target.product !== 'gemini-cli');
    }
    validateManifest(manifest, directory);
    const frontmatter = /^---\n([\s\S]+?)\n---\n([\s\S]+)$/.exec(instructions.replaceAll('\r\n', '\n'));
    requireValue(frontmatter && frontmatter[1].split('\n').includes('name: setup-suite') &&
      /^description: \S.+$/m.test(frontmatter[1]) && frontmatter[2].trim(), '无效的 Skill 入口 ' + directory);
    const bytes = Buffer.from(JSON.stringify({ manifest, instructions }) + '\n');
    const sha256 = createHash('sha256').update(bytes).digest('hex');
    bundles.push({ manifest, sha256, bytes });
  }
  requireValue(bundles.length > 0, '目录未包含 Skill');
  return bundles;
}

export function createSkillIndex(bundles, { revision, minHostVersion, privateKey }) {
  requireValue(Number.isSafeInteger(revision) && revision > 0, '修订号必须为正整数');
  requireValue(matches(minHostVersion, version), '缺少最低兼容宿主版本');
  if (bundles.some(({ manifest }) => manifest.schemaVersion === 2 || manifest.targets.some(target => target.lifecycle))) {
    const [major, minor, patch] = minHostVersion.split('.').map(BigInt);
    const required = bundles.some(({ manifest }) => manifest.schemaVersion === 2) ? 3n : 2n;
    requireValue(major > 0n || minor > 1n || (minor === 1n && patch >= required), '此 Skill 需要宿主 0.1.' + required + ' 或更高版本');
  }
  const key = createPrivateKey(privateKey);
  requireValue(key.asymmetricKeyType === 'ed25519', '发布密钥必须为 Ed25519 私钥');
  const entries = bundles.map(({ manifest, sha256 }) => ({
    name: manifest.name, platform: manifest.platform, displayName: manifest.displayName,
    version: manifest.version, sha256, path: 'packages/' + sha256 + '.json',
    targets: manifest.targets.filter((t, i, all) => all.findIndex(other => other.os === t.os && other.arch === t.arch) === i)
      .map(({ os, arch }) => ({ os, arch })),
  }));
  const payload = Buffer.from(JSON.stringify({ schemaVersion: 1, revision, minHostVersion, skills: entries }));
  return { payload: payload.toString('base64'), signature: sign(null, payload, key).toString('base64') };
}
