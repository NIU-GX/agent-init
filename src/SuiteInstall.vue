<script setup lang="ts">
import { computed, onMounted, onUnmounted, ref, watch } from "vue";
import { describeError, setup, type SuiteState } from "./setup";
import PlatformMark from "./PlatformMark.vue";
import ActionButton from "./ActionButton.vue";

const state = defineModel<SuiteState>({ required: true });
const emit = defineEmits<{ busy: [boolean] }>();
const pending = ref(false);
const busy = computed(() => pending.value || state.value.running);
const opening = ref<"ccswitch" | "orca" | null>(null);
const controlsBusy = computed(() => busy.value || opening.value !== null);
const launchFeedback = ref<{ id: string; text: string; failed: boolean } | null>(null);
let feedbackTimer: ReturnType<typeof setTimeout>;
watch(controlsBusy, value => emit("busy", value), { immediate: true });
const ready = computed(() => state.value.rows.filter(row => row.status === "ready"));
const waiting = computed(() => state.value.rows.find(row => row.status === "waiting"));
const failed = computed(() => state.value.rows.some(row => row.status === "failed"));
const complete = computed(() => state.value.rows.length > 0 && state.value.rows.every(row => ["ready", "prepared", "waiting"].includes(row.status)));
const installedCount = computed(() => state.value.rows.filter(row => ["ready", "prepared", "waiting"].includes(row.status)).length);
const hasOptionalImports = computed(() => state.value.rows.some(row => row.status === "prepared" || row.status === "waiting"));
const canOpen = computed(() => complete.value && ready.value.some(row => row.id === "orca"));
const error = ref("");
const clock = ref(Date.now());
const stepStartedAt = ref<Record<string, number>>({});
let active = true;
let timer: ReturnType<typeof setTimeout>;
const labels = { pending: "待安装", running: "执行中", prepared: "已安装", ready: "已就绪", waiting: "待验证", failed: "未完成" };
const groups = computed(() => [
  { title: "工作台工具", rows: state.value.rows.filter(row => ["ccswitch", "orca"].includes(row.id)) },
  { title: "编程 Agent", rows: state.value.rows.filter(row => !["ccswitch", "orca"].includes(row.id)) },
].filter(group => group.rows.length));
const uses: Record<string, string> = {
  ccswitch: "供应商与连接配置", orca: "多 Agent 工作台", codex: "OpenAI 命令行助手",
  claude: "Anthropic 命令行助手", agy: "Google 命令行助手",
};
function apply(next: SuiteState) {
  if (!active || next.revision < state.value.revision) return;
  const now = Date.now();
  const starts = { ...stepStartedAt.value };
  for (const row of next.rows) {
    const previous = state.value.rows.find(item => item.id === row.id);
    if (row.status !== "running") delete starts[row.id];
    else if (previous?.status !== "running" || previous.message !== row.message || !starts[row.id]) starts[row.id] = now;
  }
  stepStartedAt.value = starts;
  state.value = next;
}
function runningElapsed(id: string) {
  const started = stepStartedAt.value[id];
  return started ? Math.max(0, Math.floor((clock.value - started) / 1000)) : 0;
}
async function poll() {
  clock.value = Date.now();
  if (busy.value) {
    try { apply(await setup.suiteStatus()); }
    catch { if (active) error.value = "暂时无法读取进度，正在重新连接。"; }
  }
  if (active) timer = setTimeout(poll, 750);
}
onMounted(poll);
onUnmounted(() => { active = false; clearTimeout(timer); clearTimeout(feedbackTimer); emit("busy", false); });
async function perform(fn: () => Promise<void>) {
  if (controlsBusy.value) return;
  launchFeedback.value = null;
  pending.value = true;
  error.value = "";
  try { await fn(); } catch (cause) { error.value = describeError(cause); }
  finally { pending.value = false; }
}
function start() { void perform(async () => { apply(await setup.suiteRun()); }); }
function confirm(id: string) {
  void perform(async () => { apply(await setup.suiteConfirm(id)); });
}
function importAgent(id: string) {
  void perform(async () => {
    apply(await setup.suiteImport(id));
  });
}
async function open(id: "ccswitch" | "orca") {
  if (controlsBusy.value) return;
  clearTimeout(feedbackTimer);
  launchFeedback.value = null;
  opening.value = id;
  try {
    await setup.suiteOpen(id);
    if (active) {
      launchFeedback.value = { id, text: "已发送打开请求", failed: false };
      feedbackTimer = setTimeout(() => { launchFeedback.value = null; }, 3000);
    }
  } catch (cause) {
    launchFeedback.value = { id, text: describeError(cause), failed: true };
  } finally {
    opening.value = null;
  }
}
function importAgain(id: string) {
  void perform(async () => {
    apply(await setup.suiteImport(id));
  });
}
function message(value: string) {
  return /^[A-Za-z][A-Za-z0-9]+$/.test(value) ? describeError(value) + "（" + value + "）" : value;
}
</script>
<template>
  <section class="suite" aria-label="安装计划">
    <div class="suite-layout">
      <header class="overview">
        <div class="workspace-art" aria-hidden="true"><div class="terminal-tile"><span>›</span><i></i></div></div>
        <h1>{{ complete ? (hasOptionalImports ? "安装完成，选择要导入的 Agent" : "准备就绪") : busy ? "正在准备工作环境" : waiting ? "验证连接配置" : failed ? "部分步骤未完成" : "安装工作环境" }}</h1>
        <p class="overview-copy">{{ state.rows.length ? "根据当前 API Key 的模型权限，准备工作台和命令行工具。" : "当前 API Key 没有匹配的 Agent，可更换密钥。" }}</p>
        <div v-if="state.rows.length" class="progress-block">
          <div class="progress-caption" role="status"><span>{{ complete ? "安装完成" : "组件进度" }}</span><strong>{{ installedCount }} <em>/ {{ state.rows.length }}</em></strong></div>
          <div class="meter" aria-hidden="true"><i v-for="row in state.rows" :key="row.id" :class="row.status"></i></div>
          <small v-if="busy && state.startedAt">本轮已用 {{ Math.max(0, Math.floor((clock - state.startedAt) / 1000)) }} 秒</small>
        </div>
      <div v-if="state.rows.length" class="actions suite-actions">
        <ActionButton v-if="canOpen" :loading="opening === 'orca'" pending-label="正在打开 Orca" class="primary" :disabled="controlsBusy" @click="open('orca')">打开 Orca ↗</ActionButton>
        <ActionButton v-else-if="!complete" class="primary" :disabled="controlsBusy" :loading="busy" pending-label="正在执行" @click="start">{{ failed ? "重试未完成项" : "开始安装" }}<span class="action-arrow" aria-hidden="true">→</span></ActionButton>
        <small v-if="launchFeedback?.id === 'orca'" :role="launchFeedback.failed ? 'alert' : 'status'" :class="{'launch-error':launchFeedback.failed}">{{ launchFeedback.text }}</small>
      </div>
      </header>
      <div v-if="groups.length" class="component-panel">
        <section v-for="group in groups" :key="group.title" class="component-group">
          <h2>{{ group.title }}</h2>
          <ul class="suite-rows">
            <li v-for="row in group.rows" :key="row.id" :data-component="row.id" :data-state="row.status">
              <span class="component-icon"><PlatformMark :platform="row.id" /></span>
              <span class="component-copy">
                <strong>{{ row.name }}</strong>
                <small v-if="row.id === 'ccswitch' && row.status === 'ready' && launchFeedback?.id === 'ccswitch'" :role="launchFeedback.failed ? 'alert' : 'status'" :class="{'launch-error':launchFeedback.failed}">{{ launchFeedback.text }}</small>
                <small v-else-if="row.id === 'ccswitch' && row.status === 'ready'" class="config-ready"><i class="dot" aria-hidden="true"></i>已就绪</small>
                <small v-else>{{ row.status === 'pending' && row.message === '等待安装' ? uses[row.id] : message(row.message) }}</small>
              </span>
              <div v-if="row.status === 'prepared' || row.status === 'waiting'" class="row-actions">
                <button v-if="row.status === 'prepared'" class="config-open primary" :disabled="controlsBusy" @click="importAgent(row.id)">导入配置</button>
                <button v-else class="config-open primary" :disabled="controlsBusy" @click="confirm(row.id)">验证连接</button>
                <button v-if="row.status === 'waiting'" class="config-open secondary reimport-link" :disabled="controlsBusy" @click="importAgain(row.id)"><span aria-hidden="true">↻</span>重新导入</button>
              </div>
              <button v-else-if="row.id === 'ccswitch' && row.status === 'ready'" class="config-open secondary" :disabled="controlsBusy" :aria-busy="opening === 'ccswitch'" aria-label="在 CC Switch 中管理配置" @click="open('ccswitch')">
                {{ opening === 'ccswitch' ? '正在打开…' : '管理配置' }} <span aria-hidden="true">↗</span>
              </button>
              <span v-else class="row-status"><i v-if="row.status === 'running'" class="spinner"></i><i v-else aria-hidden="true" class="dot"></i>{{ labels[row.status] }}<template v-if="row.status === 'running'"> · {{ runningElapsed(row.id) }} 秒</template></span>
            </li>
          </ul>
        </section>
      </div>
    </div>
    <div v-if="state.events.length" class="suite-details">
      <details :open="Boolean(waiting)"><summary>AI安装执行记录（{{ state.events.length }}）</summary>
        <ol class="suite-events"><li v-for="(event,i) in state.events" :key="i">{{ event }}</li></ol>
      </details>
    </div>
    <p v-if="error" role="alert" class="error">{{ error }}</p>
  </section>
</template>
<style scoped>
.suite {
  --pine: #285749; --pine-text: #22604d; --sage: #e7eee6;
  max-width: 900px; margin: 0 auto; color: var(--ink);
}
:root[data-theme=dark] .suite {
  --pine: #b3d8b9; --pine-text: #b3d8b9; --sage: #303c33;
}
.suite-layout { display: grid; grid-template-columns: minmax(210px,.8fr) minmax(0,1.35fr); align-items: start; gap: clamp(24px,4.2vw,48px); }
.overview { padding: 8px 0; }
.workspace-art {
  display: grid; place-items: center; width: 86px; height: 70px; margin-bottom: 23px;
  background: radial-gradient(circle, color-mix(in srgb,var(--pine) 24%, transparent) 1px, transparent 1.3px) 1px 1px / 7px 7px;
}
.terminal-tile {
  width: 54px; height: 45px; display: flex; align-items: baseline; justify-content: center;
  border: 1px solid #608876; border-radius: 10px; background: linear-gradient(155deg,#547967,#284e40); color: #ecf6e8;
  box-shadow: 4px 4px 0 #a3baa4, 5px 5px 0 #769781; transform: rotate(-7deg);
}
.terminal-tile span { font: 500 36px/39px monospace; }
.terminal-tile i { width: 12px; height: 2px; margin-left: 2px; background: currentColor; }
.overview h1 { font-size: clamp(26px,3.5vw,38px); line-height: 1.24; letter-spacing: -.045em; }
.overview-copy { color: var(--muted); font-size: 14px; margin-top: 12px; max-width: 24em; line-height: 1.7; }
.progress-block { margin-top: 27px; max-width: 270px; }
.progress-caption { display: flex; align-items: baseline; justify-content: space-between; color: var(--muted); font-size: 13px; }
.progress-caption strong { color: var(--pine-text); font-size: 20px; font-variant-numeric: tabular-nums; }
.progress-caption em { color: var(--muted); font-size: 13px; font-weight: 500; font-style: normal; }
.meter { display: flex; gap: 4px; margin: 6px 0; }
.meter i { flex: 1; height: 5px; border-radius: 4px; background: var(--line); }
.meter .ready, .meter .prepared { background: var(--pine); }
.meter .running { background: #85aa96; }
.meter .waiting { background: #c2914c; }
.meter .failed { background: var(--error); }
.suite-actions { align-items: stretch; max-width: 270px; gap: 8px; }
.suite-actions .primary { flex: 1 1 100%; min-height: 42px; justify-content: space-between; background: var(--pine); color: var(--page); }
.row-actions { display: flex; flex-direction: column; align-items: flex-end; gap: 6px; min-width: 104px; }
.config-open { display: inline-flex; align-items: center; justify-content: center; gap: 7px; min-height: 34px; padding: 0 12px; border: 1px solid transparent; border-radius: 9px; font-size: 12px; font-weight: 650; letter-spacing: .01em; white-space: nowrap; cursor: pointer; transition: background-color .16s ease, border-color .16s ease, color .16s ease, transform .16s ease, box-shadow .16s ease; }
.config-open.primary { background: var(--pine); color: var(--page); box-shadow: 0 2px 5px color-mix(in srgb,var(--pine) 18%,transparent), inset 0 1px 0 #ffffff24; }
.config-open.primary:hover:enabled { transform: translateY(-1px); box-shadow: 0 4px 10px color-mix(in srgb,var(--pine) 25%,transparent); }
.config-open.secondary { border-color: var(--line); background: var(--surface); color: var(--ink); }
.config-open.secondary:hover:enabled { border-color: color-mix(in srgb,var(--pine) 45%,var(--line)); background: var(--sage); color: var(--pine-text); }
.config-open:focus-visible { outline: 2px solid var(--pine); outline-offset: 2px; }
.config-open:disabled { cursor: wait; opacity: .58; }
.config-ready { display: inline-flex; align-items: center; gap: 5px; color: var(--pine-text); }
.launch-error { color: var(--error); }
.action-arrow { font: 20px/1 sans-serif; }
.component-panel { border: 1px solid var(--line); border-radius: 15px; overflow: hidden; background: var(--surface); box-shadow: 0 9px 26px -18px #243f314a; }
.component-group h2 { background: color-mix(in srgb,var(--tint) 55%,var(--surface)); color: var(--muted); margin: 0; padding: 8px 17px; font-size: 12px; font-weight: 600; }
.component-group + .component-group { border-top: 1px solid var(--line); }
.suite-rows { margin: 0; padding: 0; list-style: none; }
.suite-rows li { display: grid; grid-template-columns: auto minmax(0,1fr) auto; align-items: center; gap: 11px; padding: 11px 16px; }
.suite-rows li + li { border-top: 1px solid color-mix(in srgb,var(--line) 65%,transparent); }
.component-icon { background: var(--surface); border-radius: 9px; width: 36px; height: 36px; display: grid; place-items: center; }
[data-component=orca] .component-icon { background: #23252c; }
.component-icon .platform-mark { width: 30px; height: 30px; object-fit: contain; }
:root:not([data-theme=dark]) [data-component=codex] .platform-mark { filter: brightness(0); }
[data-component=orca] .platform-mark { width: 25px; }
.component-copy { display: grid; gap: 2px; overflow-wrap: anywhere; }
.component-copy strong { font-size: 15px; line-height: 1.35; letter-spacing: -.02em; }
.component-copy small { font-size: 12px; line-height: 1.45; }
.row-status { display: inline-flex; align-items: center; font-variant-numeric: tabular-nums; gap: 5px; font-size: 11px; white-space: nowrap; color: var(--muted); border-radius: 12px; padding: 2px 7px; background: var(--tint); }
.dot { width: 5px; height: 5px; border-radius: 50%; background: currentColor; }
[data-state=running] { background: color-mix(in srgb,var(--sage) 42%,var(--surface)); }
[data-state=running] .row-status, [data-state=ready] .row-status { background: var(--sage); color: var(--pine-text); }
[data-state=failed] .row-status { background: color-mix(in srgb,var(--error) 10%,var(--surface)); color: var(--error); }
[data-state=waiting] .row-status { background: #f6ebcf; color: #77501e; }
.suite-details { margin-top: 20px; border-top: 1px solid var(--line); }
details { padding-top: 12px; font-size: 13px; color: var(--muted); }
summary { cursor: pointer; color: var(--ink); }
details p { margin-top: 8px; }
.suite-events { max-height: 175px; overflow: auto; overflow-wrap: anywhere; background: var(--surface); border: 1px solid var(--line); border-radius: 8px; list-style: none; margin: 10px 0; padding: 10px 14px; font-variant-numeric: tabular-nums; line-height: 1.8; }
@media (max-width: 650px) {
  .suite-layout { grid-template-columns: 1fr; gap: 18px; }
  .overview { padding: 0; }
  .workspace-art { float: right; width: 68px; height: 62px; margin: 0 0 4px 14px; }
  .progress-block { clear: both; max-width: none; margin-top: 14px; }
  .suite-actions { max-width: none; margin-top: 12px; }
  .suite-rows li { gap: 8px; padding: 10px; }
  .config-open { min-height: 32px; padding: 0 9px; font-size: 11px; }
  .row-actions { min-width: 92px; }
  .row-actions { min-width: 92px; }
}
</style>
