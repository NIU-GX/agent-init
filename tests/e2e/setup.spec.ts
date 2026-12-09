import { expect, test, type Page } from "@playwright/test";

async function desktop(page: Page, firstError?: string, delayed: string[] = [], savedKey = false, upgrade = false) {
  await page.addInitScript(({ rejectFirst, delayed, savedKey, upgrade }) => {
    const state = window as unknown as { isTauri: boolean; __TAURI_INTERNALS__: unknown; setupCalls: string[] };
    state.isTauri = true;
    state.setupCalls = [];
    let refused = false;
    let polls = 0;
    const task = (status: string, phase: string, message: string) => ({
      id: "fixture", status, phase, message, canRetry: status === "failed",
      installed: phase === "verify",
    });
    state.__TAURI_INTERNALS__ = {
      async invoke(command: string, { action }: { action: { type: string; platform?: string; key?: string } }) {
        if (command !== "setup_execute") throw new Error("Unexpected command");
        state.setupCalls.push(action.type);
        const gate = [action.type, action.platform].filter(Boolean).join(".");
        if (delayed.includes(gate)) {
          await new Promise<void>(resolve => Reflect.set(window, "resume:" + gate, resolve));
        }
        switch (action.type) {
          case "connect": {
            if (action.key === "invalid" || action.key === "invalid-key-1") throw "invalidKey";
            if (action.key === "example-key") sessionStorage.setItem("fixture-profile", "all");
            if (action.key === "new-example-key") sessionStorage.setItem("fixture-profile", "gemini");
            const profile = sessionStorage.getItem("fixture-profile");
            if (!savedKey && !profile) return null;
            const platforms = [
              { id: "codex", family: "gpt", familyName: "GPT", tool: "Codex", kind: "desktop" },
              { id: "claude", family: "claude", familyName: "Claude", tool: "Claude Code", kind: "cli" },
              { id: "antigravity", family: "gemini", familyName: "Gemini", tool: "Antigravity CLI", kind: "cli" },
            ].filter(item => profile !== "gemini" || item.family === "gemini");
            return { platforms: platforms.map(p => ({ ...p, name: p.tool, available: true,
              remembered: p.id === "codex" && !!localStorage.getItem("fixture-installed"),
              canRestore: p.id === "codex" && !!localStorage.getItem("fixture-backup") })) };
          }
          case "hasKey": return savedKey;
          case "removeKey": savedKey = false; return null;
          case "task": return action.platform === "codex" && localStorage.getItem("fixture-installed")
            ? { ...task("ready", "verify", "已读取上次安装记录。"), id: "installed:codex" } : null;
          case "forgetInstallation": localStorage.removeItem("fixture-installed"); return null;
          case "restoreConfig": localStorage.removeItem("fixture-installed"); localStorage.removeItem("fixture-backup"); return null;
          case "start":
            if (action.platform !== "codex" || !("family" in action) || action.family !== "gpt" || "key" in action) throw "invalidKey";
            if (rejectFirst && !refused) { refused = true; throw rejectFirst; }
            return upgrade ? task("running", "upgrade", "正在通过原安装渠道升级客户端。") : task("running", "download", "正在下载");
          case "snapshot":
            if (++polls === 1) return upgrade ? task("failed", "upgrade", "请关闭占用中的客户端后重试。") : task("failed", "verify", "网关暂时不可用。");
            localStorage.setItem("fixture-installed", "yes");
            localStorage.setItem("fixture-backup", "yes");
            return task("ready", "verify", "已验证连接。");
          case "retry": return task("running", "verify", "正在验证连接");
          case "launch": return null;
          default: throw new Error("Unexpected action");
        }
      },
    };
  }, { rejectFirst: firstError, delayed, savedKey, upgrade });
}

async function connect(page: Page, key = "example-key") {
  await page.getByLabel("API Key", { exact: true }).fill(key);
  await page.getByRole("button", { name: /连接并查看平台/ }).click();
}

test("网页预览首屏显示密钥页且不能连接", async ({ page }) => {
  await page.goto("/");
  await expect(page.locator(".platform-card")).toHaveCount(0);
  await expect(page.getByLabel("API Key", { exact: true })).toBeDisabled();
  await expect(page.getByRole("button", { name: /连接并查看平台/ })).toBeDisabled();
  await expect(page.getByRole("button", { name: "问题反馈" })).toHaveCount(0);
});

test("更换失败保留原连接，成功后按新权限显示平台，刷新自动恢复", async ({ page }) => {
  await desktop(page);
  await page.goto("/");
  await connect(page);
  await expect(page.locator(".platform-card")).toHaveCount(3);
  await page.getByRole("button", { name: "更换 API Key" }).click();
  await connect(page, "invalid");
  await expect(page.getByRole("alert")).toContainText("密钥无效");
  await page.getByRole("button", { name: "取消更换" }).click();
  await expect(page.locator(".platform-card")).toHaveCount(3);
  await page.getByRole("button", { name: "更换 API Key" }).click();
  await connect(page, "new-example-key");
  await expect(page.locator(".platform-card")).toHaveCount(1);
  await page.reload();
  await expect(page.locator(".platform-card")).toHaveCount(1);
  await expect(page.locator(".platform-name")).toHaveText("Gemini");
  const card = page.locator(".platform-card");
  await expect(card.locator("small")).toHaveText("Antigravity CLI");
  await card.click();
  await expect(page.locator(".config-name")).toHaveText("Gemini");
  await expect(page.locator(".config-platform small")).toHaveText("Antigravity CLI");
  await expect(page.locator("input[type=password]")).toHaveCount(0);
});

for (const hasLocal of [true, false]) {
  test(`开发模式的本地目标${hasLocal ? "可用时允许安装" : "缺失时显示原因"}`, async ({ page }) => {
    await page.addInitScript((available: boolean) => {
      Reflect.set(window, "isTauri", true);
      Reflect.set(window, "__TAURI_INTERNALS__", {
        invoke: async (_command: string, { action }: { action: { type: string } }) => {
          if (action.type === "hasKey") return true;
          if (action.type === "task") return null;
          return { platforms: [{
            family: "gpt", familyName: "GPT", tool: available ? "Codex" : "", kind: available ? "desktop" : null,
            id: "codex", name: available ? "Codex" : "GPT",
            available, skillSource: "local", unavailableReason: available ? null : "本地 Skill 尚未提供适用于本机的安装方案。",
          }] };
        },
      });
    }, hasLocal);
    await page.goto("/");
    await page.getByRole("button", { name: hasLocal ? /GPT.*Codex 桌面版/ : /GPT.*暂无可用安装方案/ }).click();
    await expect(page.getByRole("heading", { name: hasLocal ? "准备安装" : "暂无安装方案" })).toBeVisible();
    await expect(page.getByRole("button", { name: "移除此客户端密钥" })).toHaveCount(0);
    await expect(page.getByRole("button", { name: /开始安装/ })).toHaveCount(hasLocal ? 1 : 0);
    await expect(page.getByRole("button", { name: "问题反馈" })).toBeVisible();
  });
}

test("等待安装十分钟可主动反馈，失败可重试并取得编号", async ({ page }) => {
  await desktop(page, undefined, ["start.codex"]);
  await page.clock.install();
  await page.goto("/");
  await connect(page);
  await page.locator('[data-platform="codex"]').click();
  await page.getByRole("button", { name: /开始安装/ }).click();
  await page.clock.fastForward(599_000);
  await expect(page.getByRole("button", { name: "反馈安装问题" })).toBeHidden();
  await page.clock.fastForward(1000);
  await page.getByRole("button", { name: "反馈安装问题" }).click();
  await page.evaluate(() => {
    const ipc = Reflect.get(window, "__TAURI_INTERNALS__");
    const original = ipc.invoke.bind(ipc);
    const reports: unknown[] = [];
    Reflect.set(window, "reports", reports);
    ipc.invoke = (command: string, args: { action: { type: string } }) => {
      if (args.action.type !== "sendFeedback") return original(command, args);
      reports.push(args.action);
      if (reports.length === 1) throw "feedbackNetwork";
      return "d321ab05-a290-4db5-a66a-d6f0ac0f874b";
    };
  });
  await page.getByLabel("问题描述（可选）").fill("安装停在验证步骤");
  await expect(page.getByRole("dialog").locator("input[type=password]")).toHaveCount(0);
  await page.getByLabel("下载与安装", { exact: true }).check();
  await page.getByLabel("客户端连接", { exact: true }).check();
  await page.getByRole("button", { name: "发送反馈" }).click();
  await expect(page.getByRole("alert")).toContainText("无法确认");
  await page.getByRole("button", { name: "发送反馈" }).click();
  await expect(page.getByRole("dialog")).toContainText("d321ab05-a290-4db5-a66a-d6f0ac0f874b");
  const reports = await page.evaluate(() => Reflect.get(window, "reports"));
  expect(reports).toHaveLength(2);
  expect(reports[0]).toMatchObject({ platform: "codex", family: "gpt", stage: "preparing", description: "安装停在验证步骤" });
  expect(reports[0].categories).toEqual(["下载与安装", "客户端连接"]);
  expect(reports[0]).not.toHaveProperty("key");
  expect(reports[0].elapsedSeconds).toBeGreaterThanOrEqual(600);
  await page.getByRole("button", { name: "关闭" }).click();
  await expect(page.getByRole("button", { name: "反馈安装问题" })).toBeVisible();
});

test("单次提交后跟随宿主进度，验证失败可重试且不会重复安装", async ({ page }) => {
  await desktop(page);
  await page.goto("/");
  await expect(page.getByText("正在读取安装信息…")).toBeHidden();
  await connect(page);
  await page.locator('[data-platform="codex"]').click();
  await page.getByRole("button", { name: /开始安装/ }).click({ clickCount: 2 });
  await expect(page.getByText("已安装，连接未完成。网关暂时不可用。")).toBeVisible();
  await expect(page.getByRole("button", { name: /开始使用/ })).toBeHidden();
  await page.getByRole("button", { name: "重试", exact: true }).click();
  await expect(page.getByRole("heading", { name: "准备就绪" })).toBeVisible();
  await expect(page.locator(".config-name")).toHaveText("GPT");
  await expect(page.locator(".config-platform small")).toHaveText("Codex 桌面版");
  await page.getByRole("button", { name: /开始使用/ }).click();
  await expect(page.getByText("已打开客户端。")).toBeVisible();
  const calls: string[] = await page.evaluate(() => Reflect.get(window, "setupCalls"));
  expect(calls.filter(action => action === "start")).toHaveLength(1);
});

test("重启直达已安装客户端，可以启动、取消还原或确认还原", async ({ page }) => {
  await desktop(page, undefined, [], true);
  await page.goto("/");
  await page.evaluate(() => {
    localStorage.setItem("fixture-installed", "yes");
    localStorage.setItem("fixture-backup", "yes");
  });
  await page.reload();
  const actions = page.locator(".task-actions");
  await expect(actions.getByRole("button")).toHaveCount(2);
  await actions.getByRole("button", { name: /开始使用/ }).click();
  await expect(page.getByText("已打开客户端。")).toBeVisible();
  const restore = actions.getByRole("button", { name: "还原原配置" });
  page.once("dialog", dialog => dialog.dismiss());
  await restore.click();
  const calls = await page.evaluate(() => Reflect.get(window, "setupCalls"));
  expect(calls).not.toContain("restoreConfig");
  expect(calls).not.toContain("start");
  page.once("dialog", dialog => dialog.accept());
  await restore.click();
  await expect(page.getByText("已还原原配置。")).toBeVisible();
  await page.reload();
  const client = page.locator('.platform-card[data-platform="codex"]');
  await expect(client).not.toContainText("已安装");
  await client.click();
  await expect(page.getByRole("button", { name: /开始安装/ })).toBeEnabled();
  await expect(page.getByRole("button", { name: "还原原配置" })).toHaveCount(0);
});

test("旧安装缺少备份时仍可启动，提示还原不可用", async ({ page }) => {
  await desktop(page, undefined, [], true);
  await page.goto("/");
  await page.evaluate(() => localStorage.setItem("fixture-installed", "yes"));
  await page.reload();
  await expect(page.getByRole("button", { name: /开始使用/ })).toBeEnabled();
  await expect(page.getByRole("button", { name: "还原原配置" })).toBeDisabled();
  await expect(page.getByText("本机没有此客户端的配置备份。")).toBeVisible();
});

for (const [code, message] of [
  ["permission", "拒绝了读取模型列表"],
  ["skillPermission", "没有读取此平台 Skill 的权限"],
  ["emptyModelList", "模型列表为空"],
  ["piChoice", "未能选出有效模型"],
  ["piInferenceTimeout", "等待模型回复超时"],
  ["piInference", "暂时无法调用模型"],
  ["noPiModel", "需要可用的 GPT 模型"],
] as const) {
  test(`模型错误 ${code} 保留平台并允许重新准备`, async ({ page }) => {
    await desktop(page, code);
    await page.goto("/");
    await expect(page.getByText("正在读取安装信息…")).toBeHidden();
    await connect(page);
    await page.locator('[data-platform="codex"]').click();
    await page.getByRole("button", { name: /开始安装/ }).click();
    await expect(page.getByRole("alert")).toContainText(message);
    await expect(page.locator(".config-name")).toHaveText("GPT");
    await expect(page.locator("input[type=password]")).toHaveCount(0);
  });
}

test("外观随系统实时更新，手动选择立即生效并在刷新后保留", async ({ page }) => {
  await desktop(page);
  await page.emulateMedia({ colorScheme: "light" });
  await page.goto("/");
  const root = page.locator("html");
  const theme = page.getByRole("button", { name: /^切换为/ });
  await expect(theme).toHaveAccessibleName("切换为深色");
  const light = await root.evaluate(el => getComputedStyle(el).backgroundColor);
  await page.emulateMedia({ colorScheme: "dark" });
  await expect(root).not.toHaveCSS("background-color", light);
  const dark = await root.evaluate(el => getComputedStyle(el).backgroundColor);
  const field = page.getByLabel("API Key", { exact: true });
  await field.fill("example-key");
  await theme.click();
  await expect(root).toHaveCSS("background-color", light);
  await expect(field).toHaveValue("example-key");
  await page.reload();
  await expect(theme).toHaveAccessibleName("切换为深色");
  await expect(root).toHaveCSS("background-color", light);
  await theme.press("Enter");
  await expect(root).toHaveCSS("background-color", dark);
  await page.emulateMedia({ colorScheme: "light" });
  await expect(root).toHaveCSS("background-color", light);
});

test("点击粘贴通过桌面接口填入密钥，空文本和读取失败保留原输入", async ({ page }) => {
  await desktop(page);
  await page.goto("/");
  const field = page.getByLabel("API Key", { exact: true });
  await expect(field).toBeEnabled();
  await page.evaluate(() => {
    const ipc = Reflect.get(window, "__TAURI_INTERNALS__");
    const original = ipc.invoke.bind(ipc);
    const results = [" example-key\r\n", ""];
    ipc.invoke = (command: string, ...args: unknown[]) => {
      if (command !== "plugin:clipboard-manager|read_text") return original(command, ...args);
      const next = results.shift();
      if (next === undefined) throw new Error("clipboard unavailable");
      return Promise.resolve(next);
    };
  });
  const paste = page.getByRole("button", { name: "粘贴", exact: true });
  await paste.click();
  await expect(field).toHaveValue("example-key");
  await expect(field).toHaveAttribute("type", "password");
  await expect(field).toBeFocused();
  await paste.click();
  await expect(page.getByRole("alert")).toContainText("剪贴板中没有文本");
  await expect(field).toHaveValue("example-key");
  await paste.click();
  await expect(page.getByRole("alert")).toContainText("无法读取剪贴板");
  await expect(field).toHaveValue("example-key");
});

test("只有上次配置记录时，用户可重新安装或还原", async ({ page }) => {
  await desktop(page, undefined, [], true);
  await page.goto("/");
  await page.evaluate(() => localStorage.setItem("fixture-backup", "yes"));
  await page.reload();
  await page.locator('.platform-card[data-platform="codex"]').click();
  await expect(page.getByRole("heading", { name: "发现上次配置记录" })).toBeVisible();
  const buttons = page.locator(".config-body").getByRole("button");
  await expect(buttons).toHaveCount(2);
  await expect(buttons.first()).toContainText("重新安装");
  await expect(buttons.last()).toHaveText("还原原配置");
  await buttons.first().click();
  await expect(page.getByRole("list", { name: "安装阶段" })).toBeVisible();
});

test("等待反馈随真实操作结束，返回平台后忽略旧响应", async ({ page }) => {
  await desktop(page, undefined, ["connect", "task.claude", "start.codex", "snapshot", "launch"], true);
  const resume = async (gate: string) => {
    await page.waitForFunction(name => typeof Reflect.get(window, "resume:" + name) === "function", gate);
    await page.evaluate(name => Reflect.get(window, "resume:" + name)(), gate);
  };
  await page.emulateMedia({ reducedMotion: "reduce" });
  await page.goto("/");
  await expect(page.getByRole("status")).toContainText("正在检查已保存的密钥");
  await expect(page.locator(".spinner")).toHaveCSS("animation-name", "none");
  await resume("connect");
  await page.locator('[data-platform="claude"]').click();
  await expect(page.getByRole("status")).toContainText("正在读取平台状态");
  await page.getByRole("button", { name: "重选平台" }).click();
  await page.locator('[data-platform="codex"]').click();
  await resume("task.claude");
  await expect(page.locator(".config-name")).toHaveText("GPT");
  await page.getByRole("button", { name: "开始安装" }).click();
  await expect(page.getByRole("button", { name: "正在准备安装" })).toBeDisabled();
  await resume("start.codex");
  const steps = page.getByRole("list", { name: "安装阶段" });
  await expect(steps.getByRole("listitem")).toHaveCount(5);
  await expect(steps.locator(".complete")).toContainText("检查设备");
  await expect(page.locator('[aria-current="step"]')).toContainText("下载安装包");
  await expect(page.locator('[aria-current="step"] .spinner')).toBeVisible();
  await resume("snapshot");
  await expect(page.getByRole("button", { name: "重试" })).toBeVisible();
  await expect(page.locator(".spinner")).toHaveCount(0);
  await page.evaluate(() => Reflect.deleteProperty(window, "resume:snapshot"));
  await page.getByRole("button", { name: "重试" }).click();
  await resume("snapshot");
  await page.getByRole("button", { name: "开始使用" }).click();
  await expect(steps).toHaveCount(0);
  await expect(page.getByRole("button", { name: "正在打开客户端" })).toBeDisabled();
  await resume("launch");
  await expect(page.getByText("已打开客户端。")).toBeVisible();
  await expect(page.locator(".spinner")).toHaveCount(0);
});

test("复用已安装客户端时下载和安装步骤一直保留在原位", async ({ page }) => {
  await desktop(page);
  await page.goto("/");
  await page.evaluate(() => {
    const ipc = Reflect.get(window, "__TAURI_INTERNALS__");
    const invoke = ipc.invoke.bind(ipc);
    const task = { id: "existing", phase: "detect", status: "running", message: "正在检查设备。", installed: true, canRetry: false };
    ipc.invoke = async (command: string, args: { action: { type: string } }) => {
      if (args.action.type === "task") return task;
      if (args.action.type === "snapshot") {
        return { ...task, preparation: "reuse", phase: "configure", message: "正在配置连接。" };
      }
      return invoke(command, args);
    };
  });
  await connect(page);
  await page.locator('[data-platform="claude"]').click();
  const steps = page.getByRole("list", { name: "安装阶段" });
  const labels = ["检查设备", "下载安装包", "安装客户端", "配置密钥", "验证连接"];
  await expect(steps.getByRole("listitem")).toContainText(labels);
  await expect(steps.locator('[aria-current="step"]')).toContainText("配置密钥");
  await expect(steps.getByRole("listitem")).toContainText(labels);
  await expect(steps.getByRole("listitem", { name: "下载安装包（已跳过）" })).toBeVisible();
  await expect(steps.getByRole("listitem", { name: "安装客户端（已跳过）" })).toBeVisible();
});

test("自动升级显示原渠道进度，系统阻碍解除后可重试", async ({ page }) => {
  await desktop(page, undefined, ["snapshot"], false, true);
  await page.goto("/");
  await connect(page);
  await page.locator('[data-platform="codex"]').click();
  await expect(page.getByText(/按需安装或升级/)).toBeVisible();
  await page.getByRole("button", {name:"开始安装"}).click();
  await expect(page.getByRole("heading", {name:"升级客户端"})).toBeVisible();
  const steps = page.getByRole("list", { name: "安装阶段" });
  await expect(steps.getByRole("listitem")).toHaveCount(5);
  await expect(steps.locator('[aria-current="step"]')).toContainText("安装客户端");
  await page.waitForFunction(() => typeof Reflect.get(window,"resume:snapshot") === "function");
  await page.evaluate(() => Reflect.get(window,"resume:snapshot")());
  await expect(page.getByRole("status")).toContainText("占用");
  await page.evaluate(() => Reflect.deleteProperty(window,"resume:snapshot"));
  await page.getByRole("button",{name:"重试"}).click();
  await page.waitForFunction(() => typeof Reflect.get(window,"resume:snapshot") === "function");
  await page.evaluate(() => Reflect.get(window,"resume:snapshot")());
  await expect(page.getByRole("heading",{name:"准备就绪"})).toBeVisible();
});

test("受管理升级显示真实下载进度，取消等待期间继续读取宿主状态", async ({ page }) => {
  await desktop(page);
  await page.goto("/");
  await page.evaluate(() => {
    const ipc = Reflect.get(window, "__TAURI_INTERNALS__");
    const invoke = ipc.invoke.bind(ipc);
    const task = { id: "download", preparation: "upgrade", phase: "download", status: "running",
      message: "正在下载并校验安装包。", needsArtifacts: true, downloaded: 1024, total: 4096, installed: false, canRetry: false };
    let cancelling = false;
    ipc.invoke = async (command: string, args: { action: { type: string } }) => {
      switch (args.action.type) {
        case "start": return task;
        case "snapshot": return cancelling
          ? { ...task, phase: "upgrade", message: "正在等待已提交的安装或升级安全结束。" }
          : task;
        case "cancel":
          cancelling = true;
          await new Promise<void>(resolve => Reflect.set(window, "finishCancel", resolve));
          return { ...task, phase: "upgrade", status: "cancelled", message: "任务已取消。", canRetry: true };
        default: return invoke(command, args);
      }
    };
  });
  await connect(page);
  await page.locator('[data-platform="codex"]').click();
  await page.getByRole("button", { name: "开始安装" }).click();
  await expect(page.getByRole("heading", { name: "下载安装包" })).toBeVisible();
  await expect(page.getByRole("progressbar")).toHaveAttribute("value", "1024");
  await expect(page.getByText(/已下载 1 KB.*25%/)).toBeVisible();
  await page.getByRole("button", { name: "取消任务" }).click();
  await expect(page.getByRole("status")).toContainText("等待已提交的安装或升级安全结束");
  await page.evaluate(() => Reflect.get(window, "finishCancel")());
  await expect(page.getByRole("heading", { name: "已取消" })).toBeVisible();
  await expect(page.getByRole("button", { name: "重试" })).toBeEnabled();
});

async function importLinks(page: Page, launch: string[] | null) {
  await page.addInitScript(launch => {
    type Callback = (event: unknown) => void;
    const state = window as unknown as Record<string, unknown> & {
      __TAURI_INTERNALS__: { invoke: (command: string, args: Record<string, unknown>) => Promise<unknown>; transformCallback?: (cb: Callback) => number };
    };
    const internals = state.__TAURI_INTERNALS__;
    const invoke = internals.invoke;
    const callbacks = new Map<number, Callback>();
    internals.transformCallback = cb => { callbacks.set(callbacks.size + 1, cb); return callbacks.size; };
    internals.invoke = async (command, args) => {
      if (command === "plugin:deep-link|get_current") return launch;
      if (command === "plugin:event|listen") {
        const handler = callbacks.get(args.handler as number)!;
        state.openUrls = (urls: string[]) => handler({ event: args.event, id: 1, payload: urls });
        return 1;
      }
      if (command === "plugin:event|unlisten") return null;
      return invoke(command, args);
    };
  }, launch);
}

test("导入链接打开助手时自动连接，已连接时确认后才替换，其他链接忽略", async ({ page }) => {
  await desktop(page);
  await importLinks(page, ["tokenmatrix://connect?key=example-key"]);
  await page.goto("/");
  await expect(page.locator(".platform-card")).toHaveCount(3);

  const open = (url: string) => page.evaluate(url => (window as unknown as { openUrls: (u: string[]) => void }).openUrls([url]), url);
  await open("tokenmatrix://other?key=new-example-key");
  await open("https://example.com/?key=new-example-key");
  await open("tokenmatrix://connect?key=short");
  page.once("dialog", dialog => dialog.dismiss());
  await open("tokenmatrix://connect?key=new-example-key");
  await expect(page.locator(".platform-card")).toHaveCount(3);

  page.once("dialog", dialog => {
    expect(dialog.message()).toContain("替换当前连接");
    void dialog.accept();
  });
  await open("tokenmatrix://connect?key=new-example-key");
  await expect(page.locator(".platform-card")).toHaveCount(1);
  await expect(page.locator(".platform-name")).toHaveText("Gemini");
});

test("导入无效密钥时停在密钥页并显示原因", async ({ page }) => {
  await desktop(page);
  await importLinks(page, ["tokenmatrix://connect?key=invalid-key-1"]);
  await page.goto("/");
  await expect(page.getByRole("alert")).toContainText("密钥无效");
  await expect(page.getByLabel("API Key", { exact: true })).toHaveValue("invalid-key-1");
});
