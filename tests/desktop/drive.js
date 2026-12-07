// 由 CI 测试包在主 WebView 加载完成后调用。所有业务操作都通过页面控件触发。
async function drive({ agent, key }) {
  let stage = "加载安装助手";
  function visible(element) {
    return element?.getClientRects().length && !element.disabled;
  }
  function button(label) {
    return [...document.querySelectorAll("button")].find(el => visible(el) && el.innerText.includes(label));
  }
  async function waitFor(label, locate, timeout = 90000) {
    stage = label;
    const deadline = Date.now() + timeout;
    while (Date.now() < deadline) {
      const element = locate();
      if (visible(element)) return element;
      const error = document.querySelector('[role="alert"], .task-heading + .task-message');
      if (document.querySelector('[role="alert"]') || button("返回密钥页")) {
        throw Error(label + "：" + (error?.innerText || document.body.innerText));
      }
      await new Promise(resolve => setTimeout(resolve, 200));
    }
    throw Error("等待超时：" + label + "，当前页面：" + document.body.innerText);
  }
  let result;
  try {
    const input = await waitFor("输入密钥", () => document.querySelector("#api-key"));
    input.focus();
    input.value = key;
    input.dispatchEvent(new Event("input", { bubbles: true }));
    (await waitFor("连接并查看平台", () => button("连接并查看平台"))).click();
    await waitFor("读取模型目录", () => document.querySelector('section[aria-label="平台目录"]'));
    const catalog = await waitFor("读取安装平台", () => document.querySelector('.platforms[aria-busy="false"]'));
    stage = "选择客户端";
    const card = catalog.querySelector(`button[data-platform="${agent}"]`);
    if (!visible(card)) {
      // 线上日志只记录预定义的客户端名，避免输出网关返回的内容。
      const available = ["codex", "claude", "gemini", "antigravity"].filter(id =>
        catalog.querySelector(`button[data-platform="${id}"]`));
      stage = `目录缺少 ${agent}，可见客户端：${available.join("、") || "无匹配项"}`;
      throw Error(stage);
    }
    if (agent === "codex" && card.dataset.kind !== "desktop") {
      stage = "目录未提供 Codex Desktop 安装目标";
      throw Error(stage);
    }
    card.click();
    (await waitFor("开始安装", () => button("开始安装"))).click();
    const launch = await waitFor("准备就绪", () => {
      if (document.querySelector(".task-heading h1")?.innerText === "准备就绪") return button("开始使用");
    }, 480000);
    if (agent === "codex") {
      launch.click();
      await waitFor("打开 Codex Desktop", () => [...document.querySelectorAll('[role="status"]')]
        .find(el => el.innerText.includes("已打开客户端")));
    }
    result = { ready: true };
  } catch (error) {
    const detail = document.querySelector('[role="alert"], .task-message')?.textContent.trim();
    result = { ready: false, stage, detail, error: String(error) };
  }
  await window.__TAURI_INTERNALS__.invoke("plugin:event|emit", { event: "desktop-ci-result", payload: result });
}
