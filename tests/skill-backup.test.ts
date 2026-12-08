import assert from 'node:assert/strict';
import { execFile } from 'node:child_process';
import { createHash } from 'node:crypto';
import { mkdtemp, readFile, rename, rm, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import test from 'node:test';
import { promisify } from 'node:util';
import { parseSkill } from '../scripts/package-skills.mjs';

const exec = promisify(execFile);
for (const [skill, filename] of [['claude', 'settings.json'], ['codex', 'config.toml'], ['gemini', 'settings.json']]) {
  test(`${skill} 发布正文的备份命令可还原本轮字节并拒绝损坏的原件`, async t => {
    const root = await mkdtemp(join(tmpdir(), 'skill snapshot '));
    t.after(() => rm(root, { recursive: true, force: true }));
    const { instructions } = parseSkill(await readFile(new URL(`./fixtures/legacy-skills/setup-${skill}/SKILL.md`, import.meta.url), 'utf8'));
    const windows = process.platform === 'win32';
    const recipe = instructions.replaceAll('\r\n', '\n').match(windows
      ? /```powershell\n(function Copy-VerifiedSnapshot[\s\S]*?)\n```/
      : /```sh\n(copy_verified_snapshot\(\)[\s\S]*?)\n```/);
    assert.ok(recipe);
    const copy = (source: string, destination: string, bytes: Buffer) => {
      const expected = createHash('sha256').update(bytes).digest('hex');
      const env = { ...process.env, SNAP_SRC: source, SNAP_DST: destination, SNAP_HASH: expected };
      if (windows) {
        const code = "$ErrorActionPreference='Stop'\n" + recipe[1] + '\nCopy-VerifiedSnapshot $env:SNAP_SRC $env:SNAP_DST $env:SNAP_HASH';
        return exec('powershell.exe', ['-NoProfile', '-NonInteractive', '-EncodedCommand', Buffer.from(code, 'utf16le').toString('base64')], { cwd: root, env });
      }
      return exec('/bin/sh', ['-c', recipe[1] + '\ncopy_verified_snapshot "$SNAP_SRC" "$SNAP_DST" "$SNAP_HASH"'], { cwd: root, env });
    };
    const original = Buffer.from(filename.endsWith('.toml') ? '# 原设置\r\nmodel="A"\r\n' : '{"model":"A"}\r\n');
    const previous = Buffer.from(original.toString().replace('A', 'B'));
    const file = join(root, filename), first = file + '.first.bak', last = file + '.last.bak';
    await writeFile(file, original);
    await copy(file, first, original);
    await writeFile(file, previous);
    await copy(file, last, previous);
    await assert.rejects(copy(file, first, previous));
    await writeFile(file, 'C');
    if (windows) {
      const digest = (bytes: Buffer) => createHash('sha256').update(bytes).digest('hex');
      const code = "$ErrorActionPreference='Stop'\n" + recipe[1] + '\nRestore-VerifiedSnapshot $env:SNAP_SRC $env:SNAP_DST $env:SNAP_BEFORE $env:SNAP_AFTER';
      await exec('powershell.exe', ['-NoProfile', '-NonInteractive', '-EncodedCommand', Buffer.from(code, 'utf16le').toString('base64')],
        { cwd: root, env: { ...process.env, SNAP_SRC: last, SNAP_DST: file, SNAP_BEFORE: digest(previous), SNAP_AFTER: digest(Buffer.from('C')) } });
    } else {
      await copy(last, file + '.stage', previous);
      await rename(file + '.stage', file);
    }
    assert.deepEqual(await readFile(file), previous);
    assert.deepEqual(await readFile(first), original);
    await writeFile(last, 'damaged');
    await assert.rejects(copy(last, file + '.retry', previous));
    assert.deepEqual(await readFile(file), previous);
  });
}

test('Codex 在含继承读取权限的目录中私有备份、发布并恢复原文件权限', { skip: process.platform !== 'win32' }, async t => {
  const root = await mkdtemp(join(tmpdir(), 'codex acl '));
  t.after(() => rm(root, { recursive: true, force: true }));
  const { instructions } = parseSkill(await readFile(new URL('./fixtures/legacy-skills/setup-codex/SKILL.md', import.meta.url), 'utf8'));
  const block = instructions.replaceAll('\r\n', '\n').match(/```powershell\n(function Copy-VerifiedSnapshot[\s\S]*?)\n```/);
  assert.ok(block);
  const script = join(root, 'exercise.ps1');
  await writeFile(script, '\ufeff' + block[1] + `
$ErrorActionPreference = 'Stop'
$group = [Security.Principal.SecurityIdentifier]::new('S-1-5-32-545')
$dir = [IO.Directory]::CreateDirectory((Join-Path $PSScriptRoot 'home'))
$acl = $dir.GetAccessControl()
$acl.AddAccessRule([Security.AccessControl.FileSystemAccessRule]::new($group, 'ReadAndExecute', 'ObjectInherit,ContainerInherit', 'None', 'Allow'))
$dir.SetAccessControl($acl)
$file = Join-Path $dir.FullName 'config.toml'
$stage = $file + '.stage'
$backup = $file + '.bak'
$utf = [Text.UTF8Encoding]::new($false)
[IO.File]::WriteAllText($file, 'old', $utf)
function Rights($path) { [IO.File]::GetAccessControl($path).GetSecurityDescriptorSddlForm('Access') }
function Assert-Private($path) {
    $acl = [IO.File]::GetAccessControl($path)
    $rules = $acl.GetAccessRules($true,$true,[Security.Principal.SecurityIdentifier])
    if (!$acl.AreAccessRulesProtected -or $rules.Count -ne 1 -or $rules[0].IdentityReference -ne [Security.Principal.WindowsIdentity]::GetCurrent().User) {throw 'unexpected ACL'}
}
$original = Rights $file
$parentAcl = Rights $dir.FullName
Copy-VerifiedSnapshot $file $backup $env:BEFORE_HASH
Assert-Private $backup
$stream = New-CodexPrivateStream $stage
try { $value = $utf.GetBytes('new'); $stream.Write($value, 0, $value.Length) } finally { $stream.Dispose() }
Publish-CodexFile $stage $file
Assert-Private $file
Restore-VerifiedSnapshot $backup $file $env:BEFORE_HASH $env:AFTER_HASH $original
if ((Rights $file) -cne $original -or (Rights $dir.FullName) -cne $parentAcl -or [IO.File]::ReadAllText($file) -cne 'old') {throw 'incomplete restoration'}
`);
  const hash = (value: string) => createHash('sha256').update(value).digest('hex');
  await exec('powershell.exe', ['-NoProfile', '-NonInteractive', '-ExecutionPolicy', 'Bypass', '-File', script], {
    env: { ...process.env, BEFORE_HASH: hash('old'), AFTER_HASH: hash('new') },
  });
});
