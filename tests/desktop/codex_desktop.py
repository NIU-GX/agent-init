"""在临时 runner 上通过系统渠道安装 Codex Desktop，验收主窗口。"""
import json
import os
import platform
import subprocess
import sys
import time
from pathlib import Path


def powershell(script, variables):
    command = "$ErrorActionPreference='Stop'; [Console]::OutputEncoding=[Text.UTF8Encoding]::new(); " + script
    return subprocess.check_output(["powershell.exe", "-NoProfile", "-NonInteractive", "-Command", command],
                                   env={**os.environ, **variables}, text=True, encoding="utf-8").strip()


def windows_entry(identity, version, arch):
    program = powershell("""
        $rows = @(Get-AppxPackage | Where-Object PackageFamilyName -eq $env:CI_PACKAGE_FAMILY)
        if ($rows.Count -ne 1 -or $rows[0].Publisher -ne $env:CI_PUBLISHER) { throw 'Store package identity mismatch' }
        $pkg = $rows[0]
        if ($pkg.Architecture.ToString() -ne $env:CI_ARCH) { throw "Installed Store architecture $($pkg.Architecture)" }
        if ($pkg.Version.ToString() -notin @($env:CI_VERSION, "$env:CI_VERSION.0")) {
            throw "Installed Store version $($pkg.Version), expected $env:CI_VERSION"
        }
        $relative = "app/" + $env:CI_GUI
        $manifest = Get-AppxPackageManifest -Package $pkg.PackageFullName
        $main = @($manifest.Package.Applications.Application | Where-Object Id -eq 'App')
        if ($main.Count -ne 1 -or $main[0].Executable.Replace([char]92, [char]47) -ne $relative) {
            throw 'Invalid GUI entry'
        }
        Join-Path $pkg.InstallLocation $relative
    """, {"CI_PACKAGE_FAMILY": identity["application"], "CI_PUBLISHER": identity["publisher"],
          "CI_ARCH": arch, "CI_VERSION": version, "CI_GUI": identity["executable"]})
    return Path(program).resolve(strict=True)


def install(target, log):
    if target["product"] != "codex-desktop" or target["kind"] != "desktop":
        raise ValueError("任务目标必须是 Codex Desktop")
    identity = target["lifecycle"]["desktop"]
    version = target["version"]
    if sys.platform == "win32" and target["lifecycle"]["channels"] == ["msstore"]:
        subprocess.run(["winget.exe", "install", "--id", identity["package"], "--exact", "--source", "msstore",
                        "--accept-source-agreements", "--accept-package-agreements", "--disable-interactivity"],
                       stdout=log, stderr=subprocess.STDOUT, check=True, timeout=420)
        return windows_entry(identity, version, target["arch"])
    if sys.platform == "darwin" and target["lifecycle"]["channels"] == ["homebrew"]:
        cask = "homebrew/cask/" + identity["package"]
        data = json.loads(subprocess.check_output(["brew", "info", "--cask", "--json=v2", cask], stderr=log))
        record, = data["casks"]
        if record["version"].split(",")[0] != version:
            raise ValueError(f"Homebrew 提供 {record['version']}，清单要求 {version}")
        app_name, = [item["app"][0] for item in record["artifacts"] if isinstance(item, dict) and "app" in item]
        subprocess.run(["brew", "install", "--cask", "--appdir=/Applications", cask],
                       stdout=log, stderr=subprocess.STDOUT, check=True, timeout=420)
        return (Path("/Applications") / app_name / "Contents/MacOS" / identity["executable"]).resolve(strict=True)
    raise ValueError(f"未实现的桌面渠道 {platform.system()} / {target['lifecycle']['channels']}")


def verify_window(program):
    """核对可见窗口的所有者为已通过签名和同包探针验收的 GUI。"""
    program = Path(program).resolve(strict=True)
    if sys.platform == "win32":
        powershell("""
            $end = [DateTime]::UtcNow.AddSeconds(45)
            $name = [IO.Path]::GetFileNameWithoutExtension($env:CI_GUI_PATH)
            do {
                foreach ($p in Get-Process -Name $name -ErrorAction SilentlyContinue) {
                    if ($p.Path -eq $env:CI_GUI_PATH -and $p.MainWindowHandle -ne 0) { return }
                }
                Start-Sleep -Milliseconds 400
            } while ([DateTime]::UtcNow -lt $end)
            throw "GUI window not found: $env:CI_GUI_PATH"
        """, {"CI_GUI_PATH": str(program)})
        return
    from AppKit import NSRunningApplication
    from Quartz import (CGWindowListCopyWindowInfo, kCGNullWindowID, kCGWindowLayer,
                        kCGWindowListOptionOnScreenOnly, kCGWindowOwnerPID)
    deadline = time.monotonic() + 45
    while time.monotonic() < deadline:
        windows = CGWindowListCopyWindowInfo(kCGWindowListOptionOnScreenOnly, kCGNullWindowID) or []
        for pid in {w[kCGWindowOwnerPID] for w in windows if w[kCGWindowLayer] == 0}:
            app = NSRunningApplication.runningApplicationWithProcessIdentifier_(pid)
            if app and app.executableURL() and Path(app.executableURL().path()).resolve() == program:
                return
        time.sleep(0.4)
    raise RuntimeError(f"未找到桌面应用的可见窗口：{program}")


if __name__ == "__main__":
    target = json.loads(Path("setup-context.json").read_text(encoding="utf-8"))["target"]
    log_path = Path(__file__).resolve().parents[2] / "desktop-diagnostics/codex-install.log"
    with log_path.open("w", encoding="utf-8") as log:
        print(json.dumps({"program": str(install(target, log))}))
