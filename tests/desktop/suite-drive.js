// 注入一次性验收包的主 WebView。外部桌面驱动负责确认 CC Switch 的原生窗口。
async function driveSuite({ key }) {
  let stage = "连接线上目录";
  const pause = ms => new Promise(resolve => setTimeout(resolve, ms));
  const row = id => document.querySelector(`[data-component="${id}"]`);
  const button = (label, parent = document) => [...parent.querySelectorAll("button")]
    .find(el => el.innerText.includes(label) && !el.disabled && el.getClientRects().length);
  async function until(check, timeout = 90000, progress) {
    let previous;
    let end = Date.now() + timeout;
    while (Date.now() < end) {
      if (progress) {
        const current = progress();
        if (current !== previous) end = Date.now() + timeout;
        previous = current;
      }
      if (document.querySelector('[role="alert"], [data-state="failed"]')) throw Error();
      const value = check();
      if (value) return value;
      await pause(300);
    }
    throw Error();
  }
  let result;
  try {
    const input = await until(() => document.querySelector('#api-key'));
    input.value = key;
    input.dispatchEvent(new Event('input', {bubbles:true}));
    (await until(() => button('连接并查看平台'))).click();
    await until(() => document.querySelector('section[aria-label="安装计划"]'));
    const agents = ['codex', 'claude', 'agy'].filter(id => row(id));
    if (!agents.length || !row('ccswitch') || !row('orca')) throw Error();
    stage = '安装套件组件';
    (await until(() => button('开始安装'))).click();
    const installProgress = () => {
      const states = ['ccswitch', 'orca', ...agents].map(id => `${id}=${row(id)?.dataset.state}`);
      stage = `安装套件组件 (${states.join(', ')})`;
      return stage;
    };
    await until(() => agents.every(id => row(id)?.dataset.state === 'prepared') &&
      ['ccswitch','orca'].every(id => row(id)?.dataset.state === 'ready'), 30 * 60000, installProgress);
    for (const id of agents) {
      stage = `导入 ${id}`;
      (await until(() => button('导入配置', row(id)))).click();
      await until(() => row(id).dataset.state === 'waiting');
      // 配置只由 CC Switch 写入。外部窗口确认与配置落盘之间可能有延迟。
      stage = `验证 ${id}`;
      const end = Date.now() + 180000;
      do {
        (await until(() => button('验证连接', row(id)))).click();
        await Promise.resolve(); // Vue 先刷新 busy，避免把点击前的按钮误认为探针已经结束。
        await until(() => row(id).dataset.state === 'ready' || button('验证连接', row(id)), 160000);
        if (row(id).dataset.state === 'ready') break;
        const code = row(id).textContent.match(/验证未通过，可修正配置后重试 · ([A-Za-z]+)/)?.[1];
        if (code !== 'configConflict' || Date.now() >= end) {
          if (['configConflict', 'probeTimeout', 'clientExit', 'probeResponse', 'instanceChanged'].includes(code)) stage += ` (${code})`;
          throw Error();
        }
        await pause(1000);
      } while (true);
    }
    stage = '打开 Orca';
    (await until(() => button('打开 Orca'))).click();
    await until(() => [...document.querySelectorAll('[role="status"]')].some(el => el.innerText.includes('已发送打开请求')));
    result = {ready:true, agents};
  } catch {
    result = {ready:false, stage};
  }
  await window.__TAURI_INTERNALS__.invoke('plugin:event|emit', {event:'desktop-ci-result', payload:result});
}
