import { generateKeyPairSync } from 'node:crypto';
import { readFile } from 'node:fs/promises';
import { createServer } from 'node:http';
import { readBundles, createSkillIndex } from './package-skills.mjs';

const indexUrl = '/skills/index.json';
const { publicKey, privateKey } = generateKeyPairSync('ed25519');
const signingKey = privateKey.export({ format: 'pem', type: 'pkcs8' });
const config = { indexUrl, publicKey: publicKey.export({ format: 'der', type: 'spki' }).toString('base64') };
const packages = new Map();
let generation = '', revision = 0;

const server = createServer(async (request, response) => {
  function send(code, type, body) {
    response.writeHead(code, { 'Content-Type': type, 'Cache-Control': 'no-store', 'X-Content-Type-Options': 'nosniff' });
    response.end(body);
  }
  try {
    if (request.method !== 'GET') return send(405, 'text/plain', 'Method not allowed');
    const path = request.url.split('?')[0];
    if (path === '/' || path === '/platform-setup.html') {
      const page = await readFile(new URL('../platform-setup.html', import.meta.url), 'utf8');
      return send(200, 'text/html; charset=utf-8', page);
    }
    if (path === '/preview-config.json') return send(200, 'application/json', JSON.stringify(config));
    if (path === '/preview-catalog.mjs') {
      return send(200, 'text/javascript; charset=utf-8', await readFile(new URL('./preview-catalog.mjs', import.meta.url)));
    }
    if (path === indexUrl) {
      const bundles = await readBundles();
      const identity = bundles.map(bundle => bundle.sha256).join(':');
      if (identity !== generation) { generation = identity; revision++; }
      const index = createSkillIndex(bundles, { revision, minHostVersion: '0.1.4', privateKey: signingKey });
      for (const bundle of bundles) packages.set('/skills/packages/' + bundle.sha256 + '.json', bundle.bytes);
      return send(200, 'application/json', JSON.stringify(index));
    }
    if (packages.has(path)) return send(200, 'application/json', packages.get(path));
    return send(404, 'text/plain', 'Not found');
  } catch (error) {
    console.error(error.message);
    send(500, 'text/plain; charset=utf-8', '无法读取有效的 Skill 发布源');
  }
});
const port = Number(process.env.SKILL_PREVIEW_PORT || 4317);
server.listen(port, '127.0.0.1', () => console.log('Skill 浏览器模拟已就绪 http://127.0.0.1:' + server.address().port + '/'));
