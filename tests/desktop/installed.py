"""在 CI 的一次性桌面用户下测试刚安装的 Token Matrix。"""
import hashlib
import ipaddress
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

from agents import live_terminal_request, terminal_request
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
        subprocess.run(["certutil", "-f", "-addstore", "Root", str(cert)], check=True, timeout=30)
    elif sys.platform == "darwin":
        subprocess.run(["sudo", "security", "add-trusted-cert", "-d", "-r", "trustRoot", "-k",
                        "/Library/Keychains/System.keychain", str(cert)], check=True)
    else:
        subprocess.run(["sudo", "install", "-m", "644", str(cert),
                        "/usr/local/share/ca-certificates/desktop-fixture.crt"], check=True)
        subprocess.run(["sudo", "update-ca-certificates"], check=True)


def wait_for_ui(app, result):
    deadline = time.monotonic() + 720
    while not result.is_file():
        if app.poll() is not None:
            raise RuntimeError(f"桌面应用提前退出：{app.returncode}")
        if time.monotonic() >= deadline:
            raise TimeoutError("桌面应用未报告安装结果")
        time.sleep(0.3)
    return json.loads(result.read_text(encoding="utf-8"))


def stop_app(app):
    app.terminate()
    try:
        app.wait(timeout=10)
    except subprocess.TimeoutExpired:
        app.kill()
        app.wait()


def verify_codex_desktop(record):
    target = record["context"]["target"]
    entry = record["entry"]
    if target["kind"] != "desktop" or target["product"] != "codex-desktop" or entry.get("desktop") is not True:
        raise RuntimeError("安装记录与 Codex Desktop 验收目标不匹配")
    if not entry.get("probeHash"):
        raise RuntimeError("缺少桌面包内运行时探针记录")
    verify_window(entry["program"])


def test_live(agent, executable, directory):
    key = os.environ.pop("TOKEN_MATRIX_E2E_KEY", "")
    if not key.strip():
        raise RuntimeError("缺少仓库 Actions Secret TOKEN_MATRIX_E2E_KEY")
    addresses = {row[4][0] for row in socket.getaddrinfo(HOST, 443)}
    if not addresses or any(not ipaddress.ip_address(addr).is_global for addr in addresses):
        raise RuntimeError("线上验收要求 Token Matrix 域名解析到公网")
    if os.environ.get("DESKTOP_TEST_CA"):
        raise RuntimeError("线上验收要求使用系统正常的 HTTPS 信任链")
    receipt = app_data() / "setup" / f"installed-{agent}.json"
    if receipt.exists():
        raise RuntimeError("线上验收需要全新安装记录")
    result = directory / "ui.json"
    app = subprocess.Popen([str(executable)], cwd=directory, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL,
                           env={**os.environ, "DESKTOP_RESULT": str(result), "DESKTOP_AGENT": agent,
                                "DESKTOP_TEST_KEY": key})
    try:
        ui = wait_for_ui(app, result)
        if ui.get("ready") is not True:
            # 只输出代码中定义的固定错误消息，不把线上响应或页面全文写入 Actions 日志。
            detail = (ui.get("detail") or "").removeprefix("已安装，连接未完成。")
            logfile = app_data() / "logs/setup.log"
            if logfile.is_file():
                for line in logfile.read_text(encoding="utf-8").splitlines():
                    if any(tag in line for tag in (" WARN [skill.cause] ", " WARN [skill.result] ",
                                                   " WARN [skill.inference] ", " INFO [skill.probe] ")):
                        print(line.replace(key, "***"), flush=True)
            root = Path(__file__).resolve().parents[2]
            fixed_messages = (root / "src-tauri/src/setup/task.rs", root / "src/setup.ts")
            known = detail and any(json.dumps(detail, ensure_ascii=False) in file.read_text(encoding="utf-8")
                                   for file in fixed_messages)
            reason = detail if known else ""
            raise RuntimeError(f"线上桌面流程失败，阶段：{ui.get('stage', '未知')}。{reason}")
        record = json.loads(receipt.read_text(encoding="utf-8"))
        entry = record["entry"]
        if record["key_hash"] != hashlib.sha256(key.encode()).hexdigest():
            raise RuntimeError("客户端安装记录与本次 Key 不符")
        if entry["desktop"] != (record["context"]["target"]["kind"] == "desktop") or not entry["model"]:
            raise RuntimeError("客户端类型或模型不符合本项验收")
        if agent == "codex":
            verify_codex_desktop(record)
            print("真实 Key：桌面包内运行时已取得线上回复，桌面主窗口已打开", flush=True)
        else:
            challenge = "terminal-" + uuid4().hex
            project = directory / "project"
            project.mkdir()
            if live_terminal_request(agent, challenge, project, entry["model"]) != challenge:
                raise RuntimeError("安装后的终端客户端未返回本次线上验收口令")
            print("真实 Key：安装探针与新终端均已取得线上回复", flush=True)
    finally:
        stop_app(app)


def test_installed(agent, executable, directory, output):
    import certifi

    # DNS 在一次性 runner 上指向回环。即使某个客户端忽略测试代理，测试 Key 也留在本机。
    addresses = {row[4][0] for row in socket.getaddrinfo(HOST, 443)}
    if addresses != {"127.0.0.1"}:
        raise RuntimeError(f"测试网关域名未隔离：{addresses}")
    binary_dir = directory / "bin"
    binary_dir.mkdir()
    with Gateway(directory, agent, port=8443 if sys.platform == "darwin" else 443) as gateway:
        trust_fixture(gateway.cert)
        gateway.start()
        combined = directory / "roots.pem"
        combined.write_bytes(gateway.cert.read_bytes() + Path(certifi.where()).read_bytes())
        result = output / "ui.json"
        result.unlink(missing_ok=True)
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
                ui = wait_for_ui(app, result)
                if ui.get("ready") is not True:
                    raise RuntimeError(ui.get("error", "客户端未就绪"))
                if gateway.install_challenge not in gateway.answers:
                    raise AssertionError("网关未收到安装流程中的真实客户端探针")
                if agent == "codex":
                    if not gateway.entry:
                        raise AssertionError("缺少本次安装的桌面入口")
                    receipt = app_data() / "setup" / "installed-codex.json"
                    verify_codex_desktop(json.loads(receipt.read_text(encoding="utf-8")))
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
                stop_app(app)
                gateway.shutdown()
                source = app_data() / "logs/setup.log"
                if source.is_file():
                    shutil.copyfile(source, output / "setup.log")


if __name__ == "__main__":
    runner = os.environ.get("DESKTOP_RUNNER_TYPE")
    sandbox = (runner == "windows-sandbox" and sys.platform == "win32"
               and os.environ.get("USERNAME", "").lower() == "wdagutilityaccount"
               and os.environ.get("DESKTOP_TEST_MODE") == "fixture")
    if runner != "github-hosted" and not sandbox:
        sys.exit("请通过一次性 Windows 沙盒或 GitHub 托管运行机执行安装验收")
    executable = Path(os.environ["DESKTOP_EXECUTABLE"]).resolve(strict=True)
    mode = os.environ["DESKTOP_TEST_MODE"]
    with tempfile.TemporaryDirectory(prefix="desktop-ci-", ignore_cleanup_errors=True) as temp:
        if mode == "live":
            test_live(sys.argv[1], executable, Path(temp))
        elif mode == "fixture":
            output = Path("desktop-diagnostics").resolve()
            output.mkdir(exist_ok=True)
            test_installed(sys.argv[1], executable, Path(temp), output)
        else:
            sys.exit("未知验收模式")
