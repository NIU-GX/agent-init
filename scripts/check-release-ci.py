"""复用同一提交上完整成功的桌面验收。"""
import json
import os
import subprocess
import sys


def pages(endpoint):
    result = subprocess.check_output(["gh", "api", "--paginate", "--slurp", endpoint])
    return json.loads(result)


def full_acceptance(jobs):
    passed = {job["name"] for job in jobs if job["conclusion"] == "success"}
    return "构建与测试" in passed and all(
        f"线上套件 / 完整 / {platform}" in passed for platform in ("windows", "macos", "linux")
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
                print(f"使用三个平台的完整套件验收 {run['html_url']}")
                return
    sys.exit("此提交缺少完整套件验收。手动运行桌面端 CI/CD，选择 live、全部平台及 require_all。")


if __name__ == "__main__":
    main(sys.argv[1])
