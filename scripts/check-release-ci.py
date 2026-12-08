"""复用同一提交上完整成功的桌面验收。"""
import json
import os
import subprocess
import sys


def pages(endpoint):
    result = subprocess.check_output(["gh", "api", "--paginate", "--slurp", endpoint])
    return json.loads(result)


def full_acceptance(jobs):
    clients = {
        "Codex Desktop": ["windows-2025", "macos-15"],
        "Claude Code CLI": ["windows-2022", "macos-15", "ubuntu-24.04"],
        "Antigravity CLI": ["windows-2022", "macos-15", "ubuntu-24.04"],
    }
    passed = {job["name"] for job in jobs if job["conclusion"] == "success"}
    return "构建与测试" in passed and any(
        all(f"{mode} {client} / {runner}" in passed
            for client, runners in clients.items() for runner in runners)
        for mode in ("真实 Key 线上验收", "本地网关回归")
    )


def main(sha):
    repo = os.environ["GITHUB_REPOSITORY"]
    actions = f"repos/{repo}/actions"
    query = f"head_sha={sha}&event=workflow_dispatch&status=success&per_page=100"
    for page in pages(f"{actions}/workflows/desktop.yml/runs?{query}"):
        for run in page["workflow_runs"]:
            if run["head_repository"]["full_name"] != repo or run["head_sha"] != sha:
                continue
            jobs = (job for page in pages(f"{actions}/runs/{run['id']}/jobs?per_page=100") for job in page["jobs"])
            if full_acceptance(jobs):
                print(f"使用已通过的八项验收 {run['html_url']}")
                return
    sys.exit("此提交缺少完整安装验收。桌面端 CI 目前仅运行本地夹具，须等远程 Skill 更新并恢复真实安装验收后才能发布。")


if __name__ == "__main__":
    main(sys.argv[1])
