const requestOptions = { cache: 'no-store', credentials: 'omit', redirect: 'error', referrerPolicy: 'no-referrer' };
const steps = ['detect', 'download', 'install', 'configure', 'verify'];
const decode = value => Uint8Array.from(atob(value), char => char.charCodeAt(0));
const hex = bytes => Array.from(new Uint8Array(bytes), value => value.toString(16).padStart(2, '0')).join('');

async function get(url) {
  const response = await fetch(url, { ...requestOptions, signal: AbortSignal.timeout(10000) });
  if (!response.ok) throw new Error('暂时无法获取安装信息，请重试。');
  return response;
}

export async function connectCatalog() {
  const config = await (await get('/preview-config.json')).json();
  const key = await crypto.subtle.importKey('spki', decode(config.publicKey), 'Ed25519', false, ['verify']);
  const indexUrl = new URL(config.indexUrl, location.href);
  let revision = 0;
  return {
    async list() {
      const envelope = await (await get(indexUrl)).json();
      const payload = decode(envelope.payload);
      if (!await crypto.subtle.verify('Ed25519', key, decode(envelope.signature), payload)) {
        throw new Error('安装信息签名无效，请检查发布源后重试。');
      }
      const index = JSON.parse(new TextDecoder().decode(payload));
      const minimum = /^(\d+)\.(\d+)\.(\d+)$/.exec(index.minHostVersion || '');
      if (index.schemaVersion !== 1 || !minimum || +minimum[1] > 0 || +minimum[2] > 1 ||
          (+minimum[2] === 1 && +minimum[3] > 4) || !Number.isSafeInteger(index.revision) ||
          index.revision < Math.max(1, revision) || !Array.isArray(index.skills)) {
        throw new Error('此版本模拟器无法读取该安装目录。');
      }
      const entries = new Map();
      for (const entry of index.skills) {
        if (!/^[a-z][a-z0-9-]*$/.test(entry.platform) || entries.has(entry.platform) ||
            entry.name !== 'setup-' + entry.platform || !entry.displayName || !/^[0-9a-f]{64}$/.test(entry.sha256) ||
            entry.path !== 'packages/' + entry.sha256 + '.json') throw new Error('安装目录中的条目无效。');
        entries.set(entry.platform, entry);
      }
      revision = index.revision;
      return entries;
    },
    async load(entry) {
      const bytes = await (await get(new URL(entry.path, indexUrl))).arrayBuffer();
      if (hex(await crypto.subtle.digest('SHA-256', bytes)) !== entry.sha256) throw new Error('Skill 内容校验失败，请重试。');
      const { manifest, instructions } = JSON.parse(new TextDecoder().decode(bytes));
      if (![1,2].includes(manifest.schemaVersion) || manifest.platform !== entry.platform || manifest.name !== entry.name ||
          manifest.version !== entry.version || !Array.isArray(manifest.steps) || manifest.steps.length !== steps.length ||
          !steps.every((step, i) => manifest.steps[i] === step) || typeof instructions !== 'string' || !instructions.trim()) {
        throw new Error('此 Skill 与安装目录或模拟器不兼容。');
      }
      return manifest;
    },
  };
}
