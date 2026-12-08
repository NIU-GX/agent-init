"""桌面模型夹具在一次性用户中执行的准备命令。探针由 Pi 另起客户端进程。"""
import hashlib
import json
import os
import re
import shlex
import shutil
import subprocess
import sys
import tempfile
import urllib.request
from pathlib import Path
from urllib.parse import urlsplit

from agents import place_client
from codex_desktop import install


def checksum(path, algorithm="sha256"):
    with path.open("rb") as file:
        digest = hashlib.new(algorithm)
        for chunk in iter(lambda: file.read(1024 * 1024), b""):
            digest.update(chunk)
        return digest.hexdigest()


def download(record, destination):
    algo, = [name for name in ("sha256", "sha512") if record.get(name)]
    for url in record["urls"]:
        allowed = set(record.get("redirectOrigins", [])) | {"https://" + urlsplit(url).netloc}

        class Redirect(urllib.request.HTTPRedirectHandler):
            def redirect_request(self, req, fp, code, msg, headers, newurl):
                if "https://" + urlsplit(newurl).netloc not in allowed or urlsplit(newurl).scheme != "https":
                    raise ValueError("制品重定向来源不符")
                return super().redirect_request(req, fp, code, msg, headers, newurl)

        if urlsplit(url).scheme != "https":
            raise ValueError("制品来源必须为 HTTPS")
        try:
            with urllib.request.build_opener(Redirect).open(url, timeout=90) as response, destination.open("wb") as out:
                shutil.copyfileobj(response, out)
        except OSError:
            continue
        if checksum(destination, algo) == record[algo]:
            return
    raise ValueError("无法取得通过摘要校验的制品")


def packaged_probe(program):
    if sys.platform == "win32":
        candidates = [program.parent / "resources/codex.exe"]
    else:
        resources = program.parent.parent / "Resources"
        candidates = [resources / "codex-cli/CodexCLI.app/Contents/MacOS/codex", resources / "codex"]
    for path in candidates:
        if path.is_file() and path.resolve() == path:
            return path
    raise ValueError("缺少同包 Codex 运行时")


def prepare(ctx, directory):
    agent, target = ctx["platform"], ctx["target"]
    model = ctx["binding"]["model"]
    entry = dict(desktop=agent == "codex", args=[], model=model, version=target["version"])
    if entry["desktop"]:
        with (directory / "codex-install.log").open("w", encoding="utf-8") as log:
            program = install(target, log)
        probe = packaged_probe(program)
        entry.update(probe=str(probe), probeHash=checksum(probe))
    else:
        with tempfile.TemporaryDirectory(dir=directory) as stage:
            artifact = Path(stage) / "artifact"
            download(target["artifact"], artifact)
            program = Path(place_client(agent, artifact, target["artifact"]["install"], directory / "bin")["program"])
        version = subprocess.check_output([program, "--version"], text=True, timeout=30)
        if target["version"] not in re.findall(r"\b\d+\.\d+\.\d+\b", version):
            raise ValueError("客户端版本不符")
    entry.update(program=str(program), hashes=[checksum(program)])
    return entry


def profile_block(directory):
    return ('\n{ IFS= read -r GOOGLE_GEMINI_BASE_URL; IFS= read -r GEMINI_API_KEY; } < ' +
            shlex.quote(str(directory / 'agy-environment')) + '\nexport GOOGLE_GEMINI_BASE_URL GEMINI_API_KEY\n')


def cleanup(directory):
    # 仅处理本次干净安装创建的文件和值。冲突留给测试报告。
    operation = os.environ['TOKEN_MATRIX_OPERATION']
    if operation not in ('restore', 'recover', 'remove'):
        raise ValueError(operation)
    journal = directory / 'fixture-config.json'
    if not journal.exists():
        return
    state = json.loads(journal.read_text(encoding='utf-8'))
    if operation == 'recover' and state['committed']:
        return
    path = Path(state['path'])
    if state['agent'] == 'antigravity':
        if os.name == 'nt':
            import winreg
            with winreg.CreateKey(winreg.HKEY_CURRENT_USER, 'Environment') as registry:
                for name, expected in state['variables'].items():
                    if operation == 'remove' and name != 'GEMINI_API_KEY':
                        continue
                    try:
                        current, _ = winreg.QueryValueEx(registry, name)
                    except FileNotFoundError:
                        continue
                    if hashlib.sha256(current.encode()).hexdigest() != expected:
                        raise ValueError('用户环境已被修改')
                    winreg.DeleteValue(registry, name)
        else:
            file = directory / 'agy-environment'
            file.unlink(missing_ok=True)
            profile = Path.home() / '.profile'
            if profile.exists():
                text = profile.read_text(encoding='utf-8')
                profile.write_text(text.replace(profile_block(directory), ''), encoding='utf-8')
        if operation == 'remove':
            return
    if path.exists():
        if checksum(path) != state['hash']:
            raise ValueError('测试配置已被修改')
        path.unlink()
    journal.unlink()


def configure(ctx, directory):
    agent = ctx["platform"]
    key = os.environ["TOKEN_MATRIX_API_KEY"]
    base = ctx["binding"]["baseUrl"].rstrip("/").removesuffix("/v1")
    model = ctx["binding"]["model"]
    if agent == "claude":
        path = Path(os.environ["CLAUDE_CONFIG_DIR"]) / "settings.json"
        content = json.dumps({"model": model, "env": {"ANTHROPIC_BASE_URL": base, "ANTHROPIC_AUTH_TOKEN": key,
                             "CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC": "1"}})
    elif agent == "codex":
        path = Path(os.environ["CODEX_HOME"]) / "config.toml"
        content = '\n'.join(['model_provider = "OpenAI"', 'model = ' + json.dumps(model), '[model_providers.OpenAI]',
                             'name = "OpenAI"', 'wire_api = "responses"', 'requires_openai_auth = false',
                             'base_url = ' + json.dumps(base + '/v1'), 'experimental_bearer_token = ' + json.dumps(key)])
    else:
        path = Path.home() / '.gemini/antigravity-cli/settings.json'
        content = json.dumps({'modelProvider': 'gemini'})
    if path.exists():
        raise ValueError('夹具要求使用干净的用户配置')
    variables = {'GOOGLE_GEMINI_BASE_URL': base, 'GEMINI_API_KEY': key}
    journal = directory / 'fixture-config.json'
    state = {'path': str(path), 'agent': agent, 'committed': False,
             'hash': hashlib.sha256(content.encode()).hexdigest(),
             'variables': {k: hashlib.sha256(v.encode()).hexdigest() for k, v in variables.items()}}
    journal.write_text(json.dumps(state), encoding='utf-8')
    if agent == 'antigravity':
        if os.name == 'nt':
            import winreg
            with winreg.CreateKey(winreg.HKEY_CURRENT_USER, 'Environment') as registry:
                for name in variables:
                    try:
                        winreg.QueryValueEx(registry, name)
                    except FileNotFoundError:
                        continue
                    raise ValueError('夹具要求使用干净的用户环境')
                for name, value in variables.items():
                    winreg.SetValueEx(registry, name, 0, winreg.REG_SZ, value)
        else:
            # 一次性用户的终端环境。Key 只写入 0600 的数据文件。
            values = directory / 'agy-environment'
            values.touch(mode=0o600, exist_ok=False)
            values.write_text(base + '\n' + key + '\n', encoding='utf-8')
            with (Path.home() / '.profile').open('a', encoding='utf-8') as profile:
                profile.write(profile_block(directory))
    path.parent.mkdir(parents=True, exist_ok=True)
    path.touch(mode=0o600, exist_ok=False)
    path.write_bytes(content.encode())
    return path


if __name__ == '__main__':
    action, fixture_dir = sys.argv[1:]
    directory = Path(fixture_dir)
    if action == 'cleanup':
        cleanup(directory)
        sys.exit(0)
    ctx = json.loads(Path('setup-context.json').read_text(encoding='utf-8'))
    if action == 'prepare':
        print(json.dumps(prepare(ctx, directory)))
    elif action == 'configure':
        configure(ctx, directory)
    elif action == 'commit':
        journal = directory / 'fixture-config.json'
        state = json.loads(journal.read_text(encoding='utf-8'))
        state['committed'] = True
        journal.write_text(json.dumps(state), encoding='utf-8')
    else:
        raise ValueError(action)
