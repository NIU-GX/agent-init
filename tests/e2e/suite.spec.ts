import { test, expect } from "@playwright/test";
import { readFileSync } from "node:fs";

test.beforeEach(async ({page}) => {
  await page.addInitScript(() => {
    const fixture = window as unknown as {isTauri:boolean; __TAURI_INTERNALS__:unknown; launched:string[]; imports:string[]};
    fixture.isTauri = true;
    fixture.launched = [];
    fixture.imports = [];
    const ids = ["ccswitch", "orca", "codex", "agy"];
    const names = ["CC Switch", "Orca", "Codex CLI", "Antigravity CLI"];
    const rows = ids.map((id,i) => ({id, name:names[i],status:"pending",message:"等待安装"}));
    const state = {rows,events:[] as string[],revision:1,startedAt:0,running:false};
    fixture.__TAURI_INTERNALS__ = {async invoke(command:string, {action}:{action:{type:string;key?:string;component?:string}}) {
      if (command === 'plugin:event|emit') {
        Object.assign(window, {ciResult:(arguments[1] as {payload:unknown}).payload});
      }
      if (command !== "setup_execute") return null;
      switch(action.type) {
        case "connect": return action.key ? {suite:state, platforms:[]} : null;
        case "suiteRun": {
          state.revision++; state.startedAt=Date.now(); state.running=true;
          state.rows[0].status="running"; state.rows[0].message="调用 #1 · 校验安装包摘要";
          state.events.push("+1s · CC Switch · 调用 #1 · 校验安装包摘要");
          await new Promise(resolve => setTimeout(resolve, 1000));
          Object.assign(state.rows[0],{status:"ready",message:"入口已核验"});
          Object.assign(state.rows[1],{status:"ready",message:"入口已核验"});
          Object.assign(state.rows[2],{status:"prepared",message:"已安装，可按需导入配置"});
          Object.assign(state.rows[3],{status:"prepared",message:"已安装，可按需导入配置"});
          state.events.push("+3s · Codex CLI · 安装完成", "+5s · Antigravity CLI · 安装完成");
          state.running=false;state.revision+=2;return structuredClone(state);
        }
        case "suiteStatus": return structuredClone(state);
        case "suiteImport": {
          fixture.imports.push(action.component!);
          const row = state.rows.find(item => item.id === action.component)!;
          Object.assign(row,{status:"waiting",message:"已打开 CC Switch 导入窗口，完成后可验证连接"});
          state.revision++;
          return structuredClone(state);
        }
        case "suiteConfirm": {
          const row = state.rows.find(item => item.id === action.component)!;
          Object.assign(row,{status:"ready",message:"连接已验证"});
          state.revision++;
          return structuredClone(state);
        }
        case "suiteOpen": fixture.launched.push(action.component!); return null;
      }
    }};
  });
});

test("线上验收驱动按当前 Key 的计划逐项导入、验证并打开 Orca", async ({page}) => {
  await page.goto('/');
  const driver = readFileSync('tests/desktop/suite-drive.js', 'utf8');
  await page.evaluate(`(${driver})({key:'fixture-only'})`);
  expect(await page.evaluate(() => Reflect.get(window, 'ciResult'))).toEqual({ready:true, agents:['codex','agy']});
  expect(await page.evaluate(() => Reflect.get(window, 'launched'))).toEqual(['orca']);
});

test("先完成全部安装，再按 Agent 单独选择 CC Switch 导入", async ({page}) => {
  await page.goto("/");
  await page.getByLabel("API Key",{exact:true}).fill("fixture-key");
  await page.getByRole("button",{name:/连接并查看平台/}).click();
  await page.getByRole("button",{name:"开始安装"}).click();
  await expect(page.getByText("调用 #1 · 校验安装包摘要",{exact:true})).toBeVisible();
  await expect(page.locator('[data-component="codex"]')).toContainText("导入配置");
  await expect(page.locator('[data-component="agy"]')).toContainText("导入配置");
  await expect(page.getByRole("heading",{name:"安装完成，选择要导入的 Agent"})).toBeVisible();
  await page.locator('[data-component="agy"]').getByRole("button",{name:"导入配置"}).click();
  await expect(page.locator('[data-component="agy"]')).toContainText("验证连接");
  await expect(page.locator('[data-component="codex"]')).toContainText("导入配置");
  await page.locator('[data-component="agy"]').getByRole("button",{name:"验证连接"}).click();
  await expect(page.locator('[data-component="agy"]')).toContainText("已就绪");
  await expect(page.locator('[data-component="codex"]')).toContainText("导入配置");
  const imports = await page.evaluate(() => (window as unknown as {imports:string[]}).imports);
  expect(imports).toEqual(["agy"]);
  await page.getByRole("button",{name:/打开 Orca/}).click();
  await expect(page.getByRole("status").filter({hasText:"已发送打开请求"})).toBeVisible();
});

test("安装页的五个组件都能加载各自的本地图标", async ({page}) => {
  await page.addInitScript(() => {
    Object.assign(window, {isTauri:true, __TAURI_INTERNALS__:{async invoke(command:string) {
      if (command !== "setup_execute") return null;
      const ids = ["ccswitch", "orca", "codex", "claude", "agy"];
      const rows = ids.map(id => ({id, name:id, status:"pending", message:"等待安装"}));
      return {suite:{rows, events:[], revision:1, startedAt:0, running:false}, platforms:[]};
    }}});
  });
  await page.goto("/");
  const icons = page.locator(".component-icon img");
  await expect(icons).toHaveCount(5);
  await expect.poll(() => icons.evaluateAll(elements => {
    const loaded = (elements as HTMLImageElement[]).filter(img => img.complete && img.naturalWidth > 0);
    return new Set(loaded.map(img => img.currentSrc)).size;
  })).toBe(5);
});
