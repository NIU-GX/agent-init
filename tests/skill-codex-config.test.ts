import assert from 'node:assert/strict';
import { execFile } from 'node:child_process';
import { mkdtemp, readFile, rm, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import test from 'node:test';
import { promisify } from 'node:util';
import { parseSkill } from '../scripts/package-skills.mjs';

test('已安装 Codex 按字段覆盖旧配置，重配可重入，还原保留用户后续编辑', async t => {
  const dir = await mkdtemp(join(tmpdir(), 'codex merge '));
  t.after(() => rm(dir, { recursive: true, force: true }));
  const { instructions } = parseSkill(await readFile(new URL('./fixtures/legacy-skills/setup-codex/SKILL.md', import.meta.url), 'utf8'));
  const recipe = instructions.replaceAll('\r\n', '\n').match(/^```python\n# codex_toml\.py\n([\s\S]*?)\n```$/m);
  assert.ok(recipe);
  const program = join(dir, 'exercise.py');
  await writeFile(program, recipe[1] + String.raw`
from pathlib import Path
from secrets import token_hex
from tempfile import TemporaryDirectory

original = '''# 用户配置
model = "原模型"
model_provider = "Local"
[model_providers.Local]
base_url = "http://localhost/"
[model_providers.OpenAI]
experimental_bearer_token = 'prior'
env_key = 'OLD'
keep = 42
[model_providers.OpenAI.auth]
command = "previous"
[features]
image_generation = false
custom = true
'''.replace('\n', '\r\n')
binding = {'baseUrl': 'https://example.invalid/v1/', 'model': 'a"b'}
key = token_hex()
with TemporaryDirectory() as work:
    config = Path(work, 'config.toml')
    config.write_bytes(original.encode())
    backup = config.with_suffix('.first.bak')
    backup.write_bytes(config.read_bytes())
    installed, fields = configure_toml(config.read_bytes().decode(), binding, key, True)
    config.write_bytes(installed.encode())
    doc = tomllib.loads(installed)
    assert doc['model_provider'] == 'OpenAI' and doc['model'] == doc['review_model'] == 'a"b'
    assert doc['windows_wsl_setup_acknowledged'] is True
    assert doc['features'] == dict(image_generation=True, goals=True, api_key_model_discovery=True, custom=True)
    assert doc['model_providers']['Local'] == tomllib.loads(original)['model_providers']['Local']
    provider = doc['model_providers']['OpenAI']
    assert provider['model_catalog_url'] == 'https://example.invalid/v1/models'
    assert provider['experimental_bearer_token'] == key and provider['keep'] == 42
    assert 'env_key' not in provider and 'auth' not in provider
    assert '# 用户配置\r\n' in installed
    assert fields[compact(TOKEN)] == hashlib.sha256(json.dumps(key).encode()).hexdigest()
    assert fields[compact((*PROVIDER, 'env_key'))] is None and key not in compact(fields)
    assert configure_toml(installed, binding, key, True) == (installed, {compact(TOKEN): fields[compact(TOKEN)]})
    next_key = token_hex()
    second, second_fields = configure_toml(installed, {**binding, 'model': 'next'}, next_key, True)
    second_doc = tomllib.loads(second)
    assert second_doc['model'] == 'next' and field(second_doc, TOKEN) == next_key
    after_edit = second + '\r\n[other]\r\nkeep = true\r\n'
    previous = tomllib.loads(restore_toml(after_edit, installed, second_fields))
    assert previous.pop('other') == {'keep': True} and previous == doc
    edited = installed + '\r\n[projects.mine]\r\ntrust_level="trusted"\r\n'
    for removed in (False, True):
        current = edited.replace(f'experimental_bearer_token = "{key}"', '') if removed else edited
        restored = restore_toml(current, backup.read_bytes().decode(), fields, removed)
        result = tomllib.loads(restored)
        assert result.pop('projects') == {'mine': {'trust_level': 'trusted'}}
        assert result == tomllib.loads(original)
    try:
        restore_toml(edited.replace(key, 'user-changed'), original, fields)
    except ValueError as error:
        assert str(error) == 'restoreConflict'
    else:
        raise AssertionError('覆盖了另改的凭据')
    empty, empty_fields = configure_toml('', binding, key, False)
    assert 'windows_wsl_setup_acknowledged' not in tomllib.loads(empty)
    changed = empty + '\n[gui]\nscale=1\n'
    assert tomllib.loads(restore_toml(changed, '', empty_fields)) == {'gui': {'scale': 1}}
`);
  const { stdout, stderr } = await promisify(execFile)(process.platform === 'win32' ? 'python' : 'python3', ['-I', program], { cwd: dir });
  assert.equal(stdout + stderr, '');
});
