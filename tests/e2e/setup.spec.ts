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
          case "catalog":
            return { platforms: ["Codex", "Claude", "Gemini"].map(name => ({ id: name.toLowerCase(), name, available: true })) };
          case "hasKey": return savedKey;
          case "removeKey": savedKey = false; return null;
          case "task": return null;
          case "start":
            if (action.platform !== "codex" || action.key !== "example-key") throw "invalidKey";
            if (rejectFirst && !refused) { refused = true; throw rejectFirst; }
            return upgrade ? task("running", "upgrade", "正在通过原安装渠道升级客户端。") : task("running", "download", "正在下载");
          case "snapshot":
            return ++polls === 1
              ? (upgrade ? task("failed", "upgrade", "请关闭占用中的客户端后重试。") : task("failed", "verify", "网关暂时不可用。"))
              : task("ready", "verify", "已验证连接。");
          case "retry": return task("running", "verify", "正在验证连接");
          case "launch": return null;
          default: throw new Error("Unexpected action");
        }
      },
    };
  }, { rejectFirst: firstError, delayed, savedKey, upgrade });
}

test("首屏显示三平台，网页预览不能提交密钥", async ({ page }) => {
  await page.goto("/");
  await expect(page.locator(".platform-card")).toHaveCount(3);
  await expect(page.getByText("选择安装平台", { exact: true })).toHaveCount(0);
  await page.locator('[data-platform="gemini"]').click();
  await expect(page.getByRole("heading", { name: "连接配置" })).toBeVisible();
  await expect(page.locator(".config-name")).toHaveText("Gemini");
  await expect(page.getByRole("button", { name: /开始安装/ })).toBeDisabled();
  await page.getByRole("button", { name: /重选平台/ }).click();
  await expect(page.locator('[data-platform="gemini"]')).toBeFocused();
});

test("构建缺少安装配置时只显示用户提示", async ({ page }) => {
  await page.addInitScript(() => {
    Reflect.set(window, "isTauri", true);
    Reflect.set(window, "__TAURI_INTERNALS__", {
      invoke: async () => ({ platforms: [], message: "此版本暂不支持自动安装。", canRetry: false }),
    });
  });
  await page.goto("/");
  await expect(page.getByText("此版本暂不支持自动安装。")).toBeVisible();
  await expect(page.getByRole("button", { name: "重试" })).toHaveCount(0);
  await expect(page.getByText(/日志|SKILL_INDEX_URL/)).toHaveCount(0);
});

test("单次提交后跟随宿主进度，验证失败可重试且不会重复安装", async ({ page }) => {
  await desktop(page);
  await page.goto("/");
  await expect(page.getByText("正在读取安装信息…")).toBeHidden();
  await page.locator('[data-platform="codex"]').click();
  await page.getByLabel("API Key", { exact: true }).fill("example-key");
  await page.getByRole("button", { name: /开始安装/ }).click({ clickCount: 2 });
  await expect(page.getByText("已安装，连接未完成。网关暂时不可用。")).toBeVisible();
  await expect(page.getByRole("button", { name: /开始使用/ })).toBeHidden();
  await page.getByRole("button", { name: "重试", exact: true }).click();
  await expect(page.getByRole("heading", { name: "准备就绪" })).toBeVisible();
  await expect(page.locator(".config-name")).toHaveText("Codex");
  await page.getByRole("button", { name: /开始使用/ }).click();
  await expect(page.getByText("已打开客户端。")).toBeVisible();
  const calls: string[] = await page.evaluate(() => Reflect.get(window, "setupCalls"));
  expect(calls.filter(action => action === "start")).toHaveLength(1);
});

for (const [code, message] of [
  ["permission", "拒绝了读取模型列表"],
  ["emptyModelList", "模型列表为空"],
  ["piChoice", "未能选出有效模型"],
  ["piInferenceTimeout", "选择模型超时"],
  ["piInference", "暂时无法调用模型"],
  ["noPiModel", "没有安装助手可使用的模型"],
] as const) {
  test(`模型错误 ${code} 保留平台并清空密钥输入`, async ({ page }) => {
    await desktop(page, code);
    await page.goto("/");
    await expect(page.getByText("正在读取安装信息…")).toBeHidden();
    await page.locator('[data-platform="codex"]').click();
    const field = page.getByLabel("API Key", { exact: true });
    await field.fill("example-key");
    await page.getByRole("button", { name: /开始安装/ }).click();
    await expect(page.getByRole("alert")).toContainText(message);
    await expect(page.locator(".config-name")).toHaveText("Codex");
    await expect(field).toHaveValue("");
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
  await page.locator('[data-platform="codex"]').click();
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
  await page.locator('[data-platform="claude"]').click();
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

test("移除已保存密钥后直接回到平台卡片", async ({ page }) => {
  await desktop(page, undefined, [], true);
  await page.goto("/");
  const card = page.locator('.platform-card[data-platform="codex"]');
  await card.click();
  page.once("dialog", dialog => dialog.accept());
  await page.getByRole("button", { name: "移除本机密钥" }).click();
  await expect(card).toBeFocused();
  await expect(page.getByRole("status")).toHaveCount(0);
  await card.click();
  await expect(page.getByLabel("API Key", { exact: true })).toBeEnabled();
  await expect(page.getByRole("button", { name: "使用已保存的密钥" })).toHaveCount(0);
});

test("等待反馈随真实操作结束，返回平台后忽略旧响应", async ({ page }) => {
  await desktop(page, undefined, ["catalog", "task.claude", "start.codex", "snapshot", "launch"]);
  const resume = async (gate: string) => {
    await page.waitForFunction(name => typeof Reflect.get(window, "resume:" + name) === "function", gate);
    await page.evaluate(name => Reflect.get(window, "resume:" + name)(), gate);
  };
  await page.emulateMedia({ reducedMotion: "reduce" });
  await page.goto("/");
  await expect(page.getByRole("status")).toContainText("正在读取安装信息");
  await expect(page.locator(".spinner")).toHaveCSS("animation-name", "none");
  await resume("catalog");
  await page.locator('[data-platform="claude"]').click();
  await expect(page.getByRole("status")).toContainText("正在读取平台状态");
  await page.getByRole("button", { name: "重选平台" }).click();
  await page.locator('[data-platform="codex"]').click();
  const field = page.getByLabel("API Key", { exact: true });
  await field.fill("example-key");
  await resume("task.claude");
  await expect(field).toHaveValue("example-key");
  await page.getByRole("button", { name: "开始安装" }).click();
  await expect(page.getByRole("button", { name: "正在验证密钥" })).toBeDisabled();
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
  await page.locator('[data-platform="codex"]').click();
  await expect(page.getByText(/按需安装或升级/)).toBeVisible();
  await page.getByLabel("API Key", {exact:true}).fill("example-key");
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
  await page.locator('[data-platform="codex"]').click();
  await page.getByLabel("API Key", { exact: true }).fill("example-key");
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
