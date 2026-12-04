import { createHash } from 'node:crypto';
import { spawnSync } from 'node:child_process';
import { createReadStream } from 'node:fs';
import { access, mkdir, mkdtemp, readFile, readdir, rename, rm, writeFile } from 'node:fs/promises';
import { join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const version = '1.7.0';
// 官方 release 资产 ID 与该版本公布的 SHA-256。
const releases = {
  'darwin-arm64': [801243847, 'ff95a9ae160a55bb0417b35031a86c3fa52b39216999fba540b53568f2efc6eb'],
  'darwin-x64': [801243838, '427d03ed20d14ddeddbe610f56cc7a493f5880f5800e0ecae174284a0a9c4691'],
  'linux-arm64': [801243842, 'cd209cfc90fb94fb4b00ccd785a8d64a4a154f924e52f88febeb6cf36d5c9a24'],
  'linux-x64': [801243839, '42f7ed67e83f727fe51dd2746d50dc45c7d1784159a9518296a282402ac68f4a'],
  'windows-arm64': [801243956, '603d4eb1b85a233ba395aa0166c53fc219df56680a85332f0bdbfef0c98967f4'],
  'windows-x64': [801243908, 'e98bb945fb7f6917a4bea1956759ce9faf07cf6bdd8c42bfef521eccf2276a17'],
};

const platform = process.env.TAURI_ENV_PLATFORM || process.platform;
const arch = process.env.TAURI_ENV_ARCH || process.arch;
const target = ({ win32: 'windows', macos: 'darwin' }[platform] || platform)
  + '-' + ({ x86_64: 'x64', aarch64: 'arm64' }[arch] || arch);
if (!Object.hasOwn(releases, target) || process.env.TAURI_ENV_TARGET_TRIPLE?.startsWith('universal-')) {
  throw new Error('当前目标需要单独构建受支持架构的 Pi 安装包：' + target);
}
const [asset, digest] = releases[target];
const crate = fileURLToPath(new URL('../src-tauri/', import.meta.url));
const runtime = join(crate, 'resources/pi/runtime');
const binary = target.startsWith('windows-') ? 'pi.exe' : 'pi';
const stamp = version + '/' + target + '/' + digest;
const ready = async () => (await readFile(join(runtime, 'release.txt'), 'utf8')) === stamp
  && await access(join(runtime, binary)).then(() => true);

async function prepare() {
  if (await ready().catch(() => false)) return;
  const builds = join(crate, 'target/pi-prepare');
  await mkdir(builds, { recursive: true });
  const stage = await mkdtemp(join(builds, 'stage-'));
  try {
    let archive = process.env.PI_ARCHIVE_FILE && resolve(process.env.PI_ARCHIVE_FILE);
    if (!archive) {
      archive = join(stage, 'archive');
      const extension = target.startsWith('windows-') ? 'zip' : 'tar.gz';
      const urls = [
        `https://github.com/earendil-works/pi/releases/download/v${version}/pi-${target}.${extension}`,
        'https://api.github.com/repos/earendil-works/pi/releases/assets/' + asset,
      ];
      const downloaded = urls.some(url => spawnSync('curl', ['--proto', '=https', '--proto-redir', '=https', '-fsSL',
        '--retry', '2', '--connect-timeout', '10', '--max-time', '180', '-H', 'Accept: application/octet-stream',
        '-o', archive, url], { stdio: 'inherit' }).status === 0);
      if (!downloaded) throw new Error('Pi 下载失败，可用 PI_ARCHIVE_FILE 指定同版本官方压缩包');
    }
    const hash = createHash('sha256');
    for await (const chunk of createReadStream(archive)) hash.update(chunk);
    if (hash.digest('hex') !== digest) throw new Error('Pi 压缩包 SHA-256 不匹配');
    const unpacked = join(stage, 'unpacked');
    await mkdir(unpacked);
    const tar = process.platform === 'win32' ? join(process.env.SystemRoot, 'System32', 'tar.exe') : 'tar';
    const extract = spawnSync(tar, ['-xf', archive, '-C', unpacked], { stdio: 'inherit' });
    if (extract.status !== 0) throw new Error('Pi 解包失败');
    const entries = await readdir(unpacked, { withFileTypes: true });
    const folder = entries.length === 1 && entries[0].isDirectory() ? join(unpacked, entries[0].name) : unpacked;
    await access(join(folder, binary));
    await writeFile(join(folder, 'release.txt'), stamp);
    // 在同一卷中发布完整资源目录，中途失败时保留此前的可用版本。
    const previous = join(stage, 'previous');
    const replaced = await rename(runtime, previous).then(() => true).catch(error => {
      if (error.code === 'ENOENT') return false;
      throw error;
    });
    try { await rename(folder, runtime); }
    catch (error) {
      if (replaced) await rename(previous, runtime);
      throw error;
    }
  } finally {
    await rm(stage, { recursive: true, force: true });
  }
}

await prepare();
console.log('Pi', version, target, '已准备');
