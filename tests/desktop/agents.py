"""各安装目标的目录、制品安装动作和普通终端验收。"""
import json
import os
import shlex
import shutil
import subprocess
import sys
import tarfile
from pathlib import Path


# 工具名称按模型目录协议填写；桌面版由 Skill 的 kind 和 product 指定。
PI_MODEL = "gpt-5.4"
AGENTS = {
    "codex": ("Codex", "gpt", PI_MODEL),
    "claude": ("Claude Code", "claude", "claude-sonnet-4-6"),
    "antigravity": ("Antigravity CLI", "gemini", "gemini-2.5-pro"),
}


def catalog(agent):
    tool, family, model = AGENTS[agent]
    pi = {"id": PI_MODEL, "family": "gpt", "tools": [], "api_protocols": ["chat-completions"]}
    if family == "gpt":
        pi["tools"] = [tool]
        return {"data": [pi]}
    return {"data": [pi, {"id": model, "family": family, "tools": [tool]}]}


def place_client(agent, artifact, install, bin_dir):
    if agent not in ("claude", "antigravity"):
        raise ValueError(agent)
    windows = os.name == "nt"
    cmd = "agy" if agent == "antigravity" else agent
    dest = bin_dir / (cmd + (".exe" if windows else ""))
    if install["operation"] == "copyExecutable":
        shutil.copyfile(artifact, dest)
    elif install["operation"] == "extractExecutable":
        with tarfile.open(artifact) as archive:
            member = archive.getmember(install["member"])
            assert member.isfile()
            with archive.extractfile(member) as src, dest.open("xb") as out:
                shutil.copyfileobj(src, out)
    else:
        raise ValueError(install)
    dest.chmod(0o755)
    return {"program": str(dest)}


def install_command(agent, artifact=None, install=None, bin_dir=None):
    if agent == "codex":
        args = [sys.executable, str(Path(__file__).resolve().with_name("codex_desktop.py"))]
    else:
        args = [sys.executable, str(Path(__file__).resolve()), agent, artifact, install["operation"],
                install.get("member", "-"), str(bin_dir)]
    if os.name == "nt":
        return "& " + " ".join("'" + arg.replace("'", "''") + "'" for arg in args)
    return shlex.join(args)


def configuration(agent, info):
    model = AGENTS[agent][2]
    if agent == "claude":
        return json.dumps({"model": model, "env": {"ANTHROPIC_BASE_URL": "https://token-matrix.com"},
                           "apiKeyHelper": info["helperCommand"]})
    if agent == "codex":
        return (f'model = "{model}"\nmodel_provider = "token_matrix"\n'
                '[model_providers.token_matrix]\nname = "Token Matrix"\n'
                'base_url = "https://token-matrix.com/v1"\nwire_api = "responses"\n'
                f'[model_providers.token_matrix.auth]\ncommand = {json.dumps(info["helper"])}\n'
                'args = ["--client-credential", "codex"]\n')
    raise ValueError(agent)


def live_terminal_request(agent, challenge, cwd, model):
    # 启动新终端，读取安装器写入的用户 PATH 和配置。调用参数作为数据传递。
    prompt = f"Reply with only {challenge}"
    if agent == "claude":
        args = ["claude", "-p", prompt, "--output-format", "json", "--no-session-persistence", "--strict-mcp-config"]
    elif agent == "antigravity":
        args = ["agy", "--model", "gemini-api://" + model, "-p", prompt, "--output-format", "json",
                "--print-timeout", "75s"]
    else:
        raise ValueError(agent)
    env = os.environ.copy()
    if os.name == "nt":
        env["DESKTOP_CLIENT_ARGS"] = json.dumps(args[1:])
        script = """
            $ErrorActionPreference = 'Stop'
            [Console]::OutputEncoding = [Text.UTF8Encoding]::new($false)
            $env:Path = [Environment]::GetEnvironmentVariable('Path','Machine') + ';' + [Environment]::GetEnvironmentVariable('Path','User')
            foreach ($name in 'GEMINI_API_KEY','GOOGLE_GEMINI_BASE_URL') {
                $value = [Environment]::GetEnvironmentVariable($name, 'User')
                [Environment]::SetEnvironmentVariable($name, $value, 'Process')
            }
            $clientArgs = @(ConvertFrom-Json $env:DESKTOP_CLIENT_ARGS)
        """
        command = ["powershell.exe", "-NoProfile", "-NonInteractive", "-Command",
                   script + f"& {args[0]} @clientArgs\nexit $LASTEXITCODE"]
    else:
        shell = env.get("SHELL") or ("/bin/zsh" if sys.platform == "darwin" else "/bin/bash")
        command = [shell, "-lic", 'exec "$@"', shell, *args]
    result = subprocess.run(command, cwd=cwd, env=env, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL,
                            timeout=120)
    if result.returncode:
        raise RuntimeError(f"新终端中的 {args[0]} 退出码为 {result.returncode}")
    return read_reply(agent, result.stdout)


def read_reply(agent, output):
    reply = json.loads(output)
    if reply.get("error") or reply.get("is_error"):
        raise RuntimeError(f"{agent} 返回错误")
    return reply["result" if agent == "claude" else "response"].strip()


def terminal_request(agent, challenge, cwd, env, log):
    prompt = f'"Reply with only {challenge}"'
    commands = {
        "claude": f"claude -p {prompt} --output-format json --no-session-persistence --strict-mcp-config",
        "antigravity": f"agy --model gemini-api://{AGENTS[agent][2]} -p {prompt} --output-format json --print-timeout 75s",
    }
    if os.name == "nt":
        # cmd /c 直接解析剩余命令行。避免 list2cmdline 转义带空格提示词的引号。
        command = "cmd.exe /d /c " + commands[agent]
        if agent == "antigravity":
            import winreg
            # 等价于重新登录后打开终端，从安装器写入的持久化用户环境取值。
            with winreg.OpenKey(winreg.HKEY_CURRENT_USER, "Environment") as user:
                for name in ("GOOGLE_GEMINI_BASE_URL", "GEMINI_API_KEY"):
                    env[name] = winreg.QueryValueEx(user, name)[0]
    else:
        if agent == "antigravity":
            commands[agent] = '. "$HOME/.profile"; ' + commands[agent]
        command = ["/bin/sh", "-c", commands[agent]]
    result = subprocess.run(command, cwd=cwd, env=env, text=True, encoding="utf-8",
                            stdout=subprocess.PIPE, stderr=log, timeout=120)
    log.write(result.stdout)
    result.check_returncode()
    return read_reply(agent, result.stdout)


if __name__ == "__main__":
    agent, artifact, operation, member, directory = sys.argv[1:]
    print(json.dumps(place_client(agent, artifact, {"operation": operation, "member": member}, Path(directory))))
