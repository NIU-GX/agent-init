import { expect, test } from "@playwright/test";
import { spawn, type ChildProcess } from "node:child_process";
import { once } from "node:events";

let server: ChildProcess;
let origin: string;

test.beforeAll(async () => {
  server = spawn(process.execPath, ["scripts/preview-skills.mjs"], {
    env: { ...process.env, SKILL_PREVIEW_PORT: "0", SKILL_INDEX_URL: "" },
    stdio: ["ignore", "pipe", "inherit"], windowsHide: true,
  });
  const [output] = await once(server.stdout!, "data");
  origin = new URL(String(output).trim().split(" ").at(-1)!).origin;
});
test.afterAll(() => { server?.kill(); });

test("从本地签名目录读取三个 Skill，按包中的五个动作模拟", async ({ page }) => {
  const calls: string[] = [];
  page.on("request", request => {
    calls.push(request.url());
    expect(request.method()).toBe("GET");
    expect(request.headers()["authorization"]).toBeUndefined();
  });
  await page.goto(origin);
  for (const name of ["Codex", "Claude", "Gemini"]) {
    await page.locator('[data-pick="' + name.toLowerCase() + '"]').click();
    await page.getByRole("button", { name: "粘贴示例" }).click();
    await page.getByRole("button", { name: "开始安装" }).click();
    await expect(page.locator(".tm-phases li")).toHaveCount(5);
    await expect(page.locator("[data-view=ready]")).toBeVisible();
    await expect(page.locator("[data-skill-version]")).toContainText("setup-" + name.toLowerCase());
    await page.getByRole("button", { name: "安装其他平台" }).click();
  }
  expect(new Set(calls.filter(url => url.includes("/packages/"))).size).toBe(3);
  expect(calls.every(url => url.startsWith(origin + "/") && !url.includes("demo-token"))).toBe(true);
});

test("签名失败可重试，包损坏时禁止开始模拟", async ({ page }) => {
  await page.route("**/skills/index.json", async route => {
    const response = await route.fetch();
    const envelope = await response.json();
    envelope.signature = Buffer.alloc(64).toString("base64");
    await route.fulfill({ json: envelope });
  });
  await page.goto(origin);
  await expect(page.locator("[data-catalog-status]")).toContainText("签名无效");
  await page.unroute("**/skills/index.json");
  await page.getByRole("button", { name: "重试" }).click();
  await page.locator('[data-pick="codex"]').click();
  await page.route("**/packages/*.json", route => route.fulfill({ json: {} }));
  await page.getByRole("button", { name: "粘贴示例" }).click();
  await page.getByRole("button", { name: "开始安装" }).click();
  await expect(page.getByRole("alert")).toContainText("校验失败");
  await expect(page.locator("[data-view=progress]")).toBeHidden();
});

test("使用同一读取器访问替换后的 HTTPS 目录及相对包地址", async ({ page, request }) => {
  const base = "https://preview.example/releases/channel/";
  const config = await (await request.get(origin + "/preview-config.json")).json();
  await page.route("**/preview-config.json", route => route.fulfill({ json: { ...config, indexUrl: base + "index.json" } }));
  await page.route(base + "**", async route => {
    const path = route.request().url().slice(base.length);
    await route.fulfill({ response: await request.get(origin + "/skills/" + path), headers: { "Access-Control-Allow-Origin": "*", "Content-Type": "application/json" } });
  });
  await page.goto(origin);
  await page.locator('[data-pick="claude"]').click();
  await page.getByRole("button", { name: "粘贴示例" }).click();
  await page.getByRole("button", { name: "开始安装" }).click();
  await expect(page.locator("[data-view=ready]")).toBeVisible();
});
