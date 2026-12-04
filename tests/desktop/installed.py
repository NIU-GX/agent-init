"""在 CI 的一次性桌面用户下测试刚安装的 Token Matrix。"""
import json
import os
import shutil
import socket
import subprocess
import sys
import tempfile
import time
from pathlib import Path
from uuid import uuid4

import certifi

from agents import terminal_request
from codex_desktop import verify_window
from gateway import Gateway, HOST


def screenshot(file):
    if sys.platform == "win32":
        from PIL import ImageGrab
        ImageGrab.grab().save(file)
    elif sys.platform == "darwin":
        subprocess.run(["screencapture", "-x", str(file)], check=True, timeout=10)
    else:
        subprocess.run(["import", "-window", "root", str(file)], check=True, timeout=10)


def app_data():
    if sys.platform == "win32":
        return Path(os.environ["APPDATA"]) / "com.agentinit.app"
    if sys.platform == "darwin":
        return Path.home() / "Library/Application Support/com.agentinit.app"
    return Path(os.environ.get("XDG_DATA_HOME", Path.home() / ".local/share")) / "com.agentinit.app"


def trust_fixture(cert):
    # 原生客户端使用操作系统的证书库，runner 在任务结束后销毁。
    if sys.platform == "win32":
        subprocess.run(["certutil", "-user", "-addstore", "Root", str(cert)], check=True)
    elif sys.platform == "darwin":
        subprocess.run(["sudo", "security", "add-trusted-cert", "-d", "-r", "trustRoot", "-k",
                        "/Library/Keychains/System.keychain", str(cert)], check=True)
    else:
        subprocess.run(["sudo", "install", "-m", "644", str(cert),
                        "/usr/local/share/ca-certificates/desktop-fixture.crt"], check=True)
        subprocess.run(["sudo", "update-ca-certificates"], check=True)


def test_installed(agent, executable, directory, output):
    # DNS 在一次性 runner 上指向回环。即使某个客户端忽略测试代理，测试 Key 也留在本机。
    addresses = {row[4][0] for row in socket.getaddrinfo(HOST, 443)}
    if addresses != {"127.0.0.1"}:
        raise RuntimeError(f"测试网关域名未隔离：{addresses}")
    binary_dir = directory / "bin"
    binary_dir.mkdir()
    with Gateway(directory, agent) as gateway:
        trust_fixture(gateway.cert)
        gateway.start()
        combined = directory / "roots.pem"
        combined.write_bytes(gateway.cert.read_bytes() + Path(certifi.where()).read_bytes())
        result = output / "ui.json"
        env = os.environ.copy()
        env.update(PATH=str(binary_dir) + os.pathsep + env["PATH"],
                   CLAUDE_CONFIG_DIR=str(directory / "claude-profile"),
                   CODEX_HOME=str(directory / "codex-profile"),
                   CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC="1", SHELL="/bin/sh",
                   DESKTOP_RESULT=str(result), DESKTOP_AGENT=agent,
                   DESKTOP_TEST_CA=str(gateway.cert), SSL_CERT_FILE=str(combined),
                   NODE_EXTRA_CA_CERTS=str(gateway.cert), CODEX_CA_CERTIFICATE=str(combined))
        env["NO_PROXY"] = env["no_proxy"] = ",".join((env.get("NO_PROXY", ""), HOST, "localhost", "127.0.0.1"))
        work = directory / "project"
        work.mkdir()
        with (output / "desktop.log").open("w") as log:
            app = subprocess.Popen([str(executable)], cwd=directory,
                                   env={**env, "DESKTOP_TEST_KEY": gateway.key}, stdout=log, stderr=log)
            try:
                deadline = time.monotonic() + 640
                while not result.is_file():
                    if app.poll() is not None:
                        raise RuntimeError(f"桌面应用提前退出：{app.returncode}")
                    if time.monotonic() >= deadline:
                        raise TimeoutError("桌面应用未报告安装结果")
                    time.sleep(0.3)
                ui = json.loads(result.read_text(encoding="utf-8"))
                if ui.get("ready") is not True:
                    raise RuntimeError(ui.get("error", "客户端未就绪"))
                if not any(a.startswith("OK-") for a in gateway.answers):
                    raise AssertionError("网关未收到安装流程中的真实客户端探针")
                if agent == "codex":
                    if not gateway.entry:
                        raise AssertionError("缺少本次安装的桌面入口")
                    verify_window(gateway.entry["program"])
                    print("Codex Desktop 同包请求和 GUI 窗口已通过验收", flush=True)
                    return
                challenge = "terminal-" + uuid4().hex
                # 新 shell 按普通命令名查找客户端，只复用安装器实际配置的凭据。
                with (output / "terminal.log").open("w", encoding="utf-8") as terminal:
                    answer = terminal_request(agent, challenge, work, env.copy(), terminal)
                if answer != challenge or challenge not in gateway.answers:
                    raise AssertionError(f"新 shell 中调用 {agent} 未取得本次请求的回复")
                print("桌面安装探针和新 shell 请求均已通过", flush=True)
            except BaseException:
                try:
                    screenshot(output / "desktop.png")
                except Exception as error:
                    print("截图失败", error, file=sys.stderr)
                raise
            finally:
                app.terminate()
                try:
                    app.wait(timeout=10)
                except subprocess.TimeoutExpired:
                    app.kill()
                    app.wait()
                gateway.shutdown()
                source = app_data() / "logs/setup.log"
                if source.is_file():
                    shutil.copyfile(source, output / "setup.log")


if __name__ == "__main__":
    if os.environ.get("DESKTOP_RUNNER_TYPE") != "github-hosted":
        sys.exit("本脚本需要 GitHub 托管的一次性 runner 来隔离证书和系统凭据")
    output = Path("desktop-diagnostics").resolve()
    output.mkdir(exist_ok=True)
    executable = Path(os.environ["DESKTOP_EXECUTABLE"]).resolve(strict=True)
    with tempfile.TemporaryDirectory(prefix="desktop-ci-") as temp:
        test_installed(sys.argv[1], executable, Path(temp), output)
