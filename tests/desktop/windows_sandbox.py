"""在本机一次性 Windows 沙盒中安装测试包，并通过本地网关验收客户端。"""
import argparse
import json
import os
import shutil
import subprocess
import tempfile
import time
import xml.etree.ElementTree as ET
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
TARGET = "x86_64-pc-windows-msvc"


def sandbox_config(inputs, output, agent):
    config = ET.Element("Configuration")
    ET.SubElement(config, "ClipboardRedirection").text = "Disable"
    folders = ET.SubElement(config, "MappedFolders")
    for source, dest, readonly in [(inputs, r"C:\fixture", True), (output, r"C:\results", False)]:
        folder = ET.SubElement(folders, "MappedFolder")
        ET.SubElement(folder, "HostFolder").text = str(source)
        ET.SubElement(folder, "SandboxFolder").text = dest
        ET.SubElement(folder, "ReadOnly").text = str(readonly).lower()
    login = ET.SubElement(config, "LogonCommand")
    ET.SubElement(login, "Command").text = (
        rf'powershell.exe -NoProfile -ExecutionPolicy Bypass -File C:\fixture\guest.ps1 {agent}'
    )
    return ET.ElementTree(config)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("agent", choices=["claude", "antigravity", "codex"])
    agent = parser.parse_args().agent
    if os.name != "nt" or not shutil.which("WindowsSandbox.exe"):
        raise SystemExit("请先启用 Windows 沙盒，并完成 Windows 要求的重启。")
    # 单独命名测试安装包，避免覆盖正常打包的发布文件。
    with tempfile.TemporaryDirectory(prefix="desktop-sandbox-") as temp:
        work = Path(temp)
        inputs = work / "input"
        inputs.mkdir()
        config = work / "tauri.e2e.json"
        config.write_text(json.dumps({"productName": "Token Matrix E2E"}), encoding="utf-8")
        subprocess.run(["npm.cmd", "run", "tauri", "--", "build", "--ci", "--target", TARGET,
                        "--config", str(config), "--bundles", "nsis", "--features=desktop-e2e", "--", "--locked"],
                       cwd=ROOT, env={**os.environ, "TAURI_ENV_ARCH": "x86_64"}, check=True)
        version = json.loads((ROOT / "src-tauri/tauri.conf.json").read_text(encoding="utf-8"))["version"]
        target = Path(os.environ.get("CARGO_TARGET_DIR", ROOT / "src-tauri/target"))
        installer = target / TARGET / "release/bundle/nsis" / f"Token Matrix E2E_{version}_x64-setup.exe"
        shutil.copyfile(installer, inputs / "setup.exe")
        for file in (ROOT / "tests/desktop").glob("*.py"):
            destination = inputs / "tests/desktop" / file.name
            destination.parent.mkdir(parents=True, exist_ok=True)
            shutil.copyfile(file, destination)
        for skill in (ROOT / "skills").glob("setup-*/SKILL.md"):
            destination = inputs / skill.relative_to(ROOT)
            destination.parent.mkdir(parents=True, exist_ok=True)
            shutil.copyfile(skill, destination)
        shutil.copyfile(ROOT / "tests/desktop/sandbox-guest.ps1", inputs / "guest.ps1")
        diagnostics = ROOT / "desktop-diagnostics"
        diagnostics.mkdir(exist_ok=True)
        output = Path(tempfile.mkdtemp(prefix=agent + "-", dir=diagnostics))
        wsb = work / "desktop.wsb"
        sandbox_config(inputs, output, agent).write(wsb, encoding="utf-8", xml_declaration=True)
        print(f"沙盒运行日志和诊断：{output}", flush=True)
        os.startfile(wsb)
        deadline = time.monotonic() + 1800
        status = output / "exit-code.txt"
        while not status.exists():
            if time.monotonic() >= deadline:
                raise SystemExit(f"等待沙盒结果超时，请查看 {output} 并关闭本次沙盒。")
            time.sleep(1)
        code = int(status.read_text().strip())
        print(f"{agent} 验收{'通过' if code == 0 else '失败'}，日志：{output}")
        return code


if __name__ == "__main__":
    raise SystemExit(main())
