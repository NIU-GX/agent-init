import { spawnSync } from "node:child_process";
import { existsSync } from "node:fs";
import { homedir, userInfo } from "node:os";
import { basename, isAbsolute, join } from "node:path";

const windows = process.platform === "win32";
export const environmentFile = (root) => join(root, "antigravity-environment");

// Windows 的终端从父进程继承用户环境。写注册表后通过 .NET 通知 Explorer。
// 所有值通过 stdin/stdout 的私有管道传递；测试只访问独立的临时注册表项。
export function userEnvironment(before, after) {
  const fixture = process.env.AGENT_INIT_TEST_AGY_REGISTRY;
  if (fixture && !/^[a-f0-9-]{36}$/.test(fixture)) throw Error("storage");
  const subkey = fixture ? "Software\\AgentInitTests\\" + fixture : "Environment";
  const command = `
    $ErrorActionPreference='Stop'
    [void][Reflection.Assembly]::LoadWithPartialName('System.Web.Extensions')
    $json=[System.Web.Script.Serialization.JavaScriptSerializer]::new()
    $op=$json.DeserializeObject([Console]::In.ReadLine())
    $names=@('GOOGLE_GEMINI_BASE_URL','GEMINI_API_KEY')
    $reg=if ($op.write) { [Microsoft.Win32.Registry]::CurrentUser.CreateSubKey($op.path) }
         else { [Microsoft.Win32.Registry]::CurrentUser.OpenSubKey($op.path) }
    if ($null -eq $reg) { [Console]::Write('["",""]'); exit 0 }
    try {
      $values=@(foreach ($n in $names) {
        if ($reg.GetValueNames() -contains $n -and $reg.GetValueKind($n) -ne 'String') {exit 2}
        [string]$reg.GetValue($n,'')
      })
      if ($op.write) {
        if ($values[0] -cne $op.before[0] -or $values[1] -cne $op.before[1]) {exit 2}
        function Set-Value($i,$v) {
          if ($op.path -eq 'Environment') {
            [Environment]::SetEnvironmentVariable($names[$i], $v, 'User')
          } elseif ($v) { $reg.SetValue($names[$i], $v) } else { $reg.DeleteValue($names[$i],$false) }
        }
        try { for ($i=0;$i -lt 2;$i++) { if ($values[$i] -cne $op.after[$i]) { Set-Value $i $op.after[$i] } } }
        catch { for ($i=0;$i -lt 2;$i++) { Set-Value $i $values[$i] }; throw }
      } else { [Console]::Write($json.Serialize([string[]]$values)) }
    } finally { $reg.Dispose() }
    if ($op.write -and $op.path -ne 'Environment' -and !$op.after[0] -and !$op.after[1]) {
      [Microsoft.Win32.Registry]::CurrentUser.DeleteSubKey($op.path,$false)
    }
  `;
  const pair = (text) => text ? text.split("\n").slice(0, 2) : ["", ""];
  const write = after !== undefined;
  const result = spawnSync(join(process.env.SystemRoot, "System32/WindowsPowerShell/v1.0/powershell.exe"),
    ["-NoProfile", "-NonInteractive", "-Command", command], {
      input: JSON.stringify({ path: subkey, write, before: pair(before), after: pair(after) }) + "\n",
      encoding: "utf8", windowsHide: true, timeout: 20000,
    });
  if (result.status !== 0) throw Error(result.status === 2 ? "configConflict" : "storage");
  if (!write) {
    const [url, key] = JSON.parse(result.stdout);
    if (/[\r\n]/.test(url) || /[\r\n]/.test(key)) throw Error("configConflict");
    return url || key ? url + "\n" + key + "\n" : null;
  }
}

export function agyProfiles(env = process.env) {
  if (windows) return [];
  const home = env.HOME || homedir();
  const shell = basename(env.SHELL || userInfo().shell || (process.platform === "darwin" ? "zsh" : "bash"));
  if (shell === "zsh") return [join(env.ZDOTDIR || home, ".zshrc")];
  if (shell === "fish") return [join(env.XDG_CONFIG_HOME || join(home, ".config"), "fish/conf.d/token-matrix-agy.fish")];
  if (shell !== "bash" && shell !== "sh") throw Error("terminalEntry");
  const login = [".bash_profile", ".bash_login", ".profile"].map((name) => join(home, name)).find(existsSync);
  return shell === "sh" ? [join(home, ".profile")] : [join(home, ".bashrc"), login || join(home, ".profile")];
}

export function profileBlock(path, root) {
  const file = environmentFile(root);
  if (!isAbsolute(file) || /[\r\n]/.test(file)) throw Error("profileWrite");
  const fish = path.endsWith(".fish");
  const quoted = "'" + (fish ? file.replaceAll("\\", "\\\\").replaceAll("'", "\\'") : file.replaceAll("'", "'\\''")) + "'";
  const lines = fish
    ? ["if test -r " + quoted, "  begin", "    read -gx GOOGLE_GEMINI_BASE_URL", "    read -gx GEMINI_API_KEY", "  end < " + quoted, "end"]
    : ["if [ -r " + quoted + " ]; then", "  { IFS= read -r GOOGLE_GEMINI_BASE_URL && IFS= read -r GEMINI_API_KEY &&",
      "    export GOOGLE_GEMINI_BASE_URL GEMINI_API_KEY; } < " + quoted, "fi"];
  return "\n# Token Matrix: Antigravity CLI\n" + lines.join("\n") + "\n# End Token Matrix: Antigravity CLI\n";
}
