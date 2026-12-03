import { expect, test, type Page } from "@playwright/test";

async function desktop(page: Page, firstError?: string) {
  await page.addInitScript((rejectFirst) => {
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
        switch (action.type) {
          case "catalog":
            return { platforms: ["Codex", "Claude", "Gemini"].map(name => ({ id: name.toLowerCase(), name, available: true })) };
          case "hasKey": return false;
          case "task": return null;
          case "start":
            if (action.platform !== "codex" || action.key !== "example-key") throw "invalidKey";
            if (rejectFirst && !refused) { refused = true; throw rejectFirst; }
            return task("running", "download", "正在下载");
          case "snapshot":
            return ++polls === 1
              ? task("failed", "verify", "网关暂时不可用。")
              : task("ready", "verify", "已验证连接。");
          case "retry": return task("running", "verify", "正在验证连接");
          case "launch": return null;
          default: throw new Error("Unexpected action");
        }
      },
    };
  }, firstError);
}

test("首屏按原型显示三平台，网页预览不能提交密钥", async ({ page }) => {
  await page.goto("/");
  await expect(page.locator(".platform-card")).toHaveCount(3);
  await page.locator('[data-platform="gemini"]').click();
  await expect(page.getByRole("heading", { name: "为 Gemini 填入密钥" })).toBeVisible();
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
  await expect(page.getByRole("heading", { name: "Codex 准备好了" })).toBeVisible();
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
    await expect(page.getByRole("heading", { name: "为 Codex 填入密钥" })).toBeVisible();
    await expect(field).toHaveValue("");
  });
}
