// 由 CI 测试包在主 WebView 加载完成后调用。所有业务操作都通过页面控件触发。
async function drive({ agent, key }) {
  function visible(element) {
    return element?.getClientRects().length && !element.disabled;
  }
  function button(label) {
    return [...document.querySelectorAll("button")].find(el => visible(el) && el.innerText.includes(label));
  }
  async function waitFor(label, locate, timeout = 90000) {
    const deadline = Date.now() + timeout;
    while (Date.now() < deadline) {
      const element = locate();
      if (visible(element)) return element;
      const error = document.querySelector('[role="alert"], .task-heading + .task-message');
      if (document.querySelector('[role="alert"]') || button("重试") && button("返回密钥页")) {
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
    const card = await waitFor(agent, () => document.querySelector(`button.platform-card[data-platform="${agent}"]`));
    if (agent === "codex" && !card.innerText.includes("桌面版")) throw Error("目录未选中 Codex Desktop");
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
    result = { ready: false, error: String(error) };
  }
  await window.__TAURI_INTERNALS__.invoke("plugin:event|emit", { event: "desktop-ci-result", payload: result });
}
