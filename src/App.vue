<script setup lang="ts">
import { computed, nextTick, onMounted, onUnmounted, ref, watch } from "vue";
import FeedbackDialog from "./FeedbackDialog.vue";
import BrandLogo from "./BrandLogo.vue";
import PlatformMark from "./PlatformMark.vue";
import ThemeSwitch from "./ThemeSwitch.vue";
import ActionButton from "./ActionButton.vue";
import { readText } from "@tauri-apps/plugin-clipboard-manager";
import codexCover from "./assets/platforms/codex.webp";
import claudeCover from "./assets/platforms/claude.webp";
import geminiCover from "./assets/platforms/gemini.webp";
import { describeError, phases, setup, watchImports, type Platform, type SetupTask } from "./setup";
import "./style.css";

const desktop = setup.desktop();
const covers: Record<string, string> = {
  gpt: codexCover,
  claude: claudeCover,
  gemini: geminiCover,
};
function toolLabel(platform: Platform) {
  if (!platform.tool) return "暂无可用安装方案";
  if (platform.kind === "desktop") return platform.tool + " 桌面版";
  return /\bCLI$/i.test(platform.tool) ? platform.tool : platform.tool + " CLI";
}
type Operation = "start" | "connect" | "paste" | "retry" | "cancel" | "launch" | "directory" | "remove" | "forget" | "restoreConfig";
const platforms = ref<Platform[]>([]);
const connected = ref(false);
const editingKey = ref(true);
const retrySaved = ref(false);
const catalogMessage = ref("");
const catalogCanRetry = ref(true);
const catalogLoading = ref(desktop);
const selected = ref<Platform | null>(null);
const saved = ref(false);
const key = ref("");
const error = ref("");
const notice = ref("");
const pending = ref<Operation | null>(null);
const busy = computed(() => pending.value !== null);
const readingPlatform = ref(false);
const task = ref<SetupTask | null>(null);
const directory = ref<string | null>(null);
const input = ref<HTMLInputElement | null>(null);
const title = ref<HTMLElement | null>(null);
const cards = ref<HTMLElement | null>(null);
const step = computed(() => {
  const phase = task.value?.phase;
  return phases.findIndex(item => item.id === (phase === "upgrade" ? "install" : phase));
});
function skipped(index: number) {
  if (index >= step.value) return false;
  const phase = phases[index].id;
  if (phase === "download") return task.value?.preparation === "reuse" || task.value?.needsArtifacts === false;
  return phase === "install" && task.value?.preparation === "reuse";
}
const phaseTitle = computed(() => task.value?.phase === "upgrade" ? "升级客户端" : phases[step.value]?.name ?? "正在准备");
const transfer = computed(() => {
  const t = task.value;
  if (t?.status !== "running" || t.phase !== "download" || t.downloaded === undefined) return null;
  return { bytes: t.downloaded, total: t.total && t.total > 0 ? t.total : null };
});
const ready = computed(() => task.value?.status === "ready");
const feedback = ref<InstanceType<typeof FeedbackDialog> | null>(null);
const submittedAt = ref<number | null>(null);
const longWait = ref(false);
const preparing = computed(() => ["start", "retry"].includes(pending.value ?? ""));
const installSince = computed(() => {
  if (preparing.value) return submittedAt.value;
  if (task.value?.status === "running") return submittedAt.value ?? task.value.startedAt;
  return null;
});
watch(installSince, (since, _, onCleanup) => {
  longWait.value = false;
  if (!since) return;
  const timer = setTimeout(() => { longWait.value = true; }, Math.max(0, since + 600_000 - Date.now()));
  onCleanup(() => clearTimeout(timer));
});
const feedbackStage = computed(() => {
  if (preparing.value) return "preparing";
  if (task.value) return task.value.status === "running" ? "installing" : task.value.status;
  if (error.value || catalogMessage.value) return "failed";
  return selected.value ? "configuration" : "catalog";
});
const stopped = computed(() => task.value?.status === "failed" || task.value?.status === "cancelled");
let timer: ReturnType<typeof setTimeout> | undefined;
let active = true;
let viewGeneration = 0;

async function connect(value: string | null) {
  const result = await setup.connect(value);
  retrySaved.value = false;
  if (!result) {
    connected.value = false;
    editingKey.value = true;
    platforms.value = [];
    return;
  }
  connected.value = true;
  editingKey.value = false;
  key.value = "";
  platforms.value = result.platforms;
  catalogMessage.value = result.message ?? "";
  catalogCanRetry.value = result.canRetry ?? true;
  await nextTick();
  cards.value?.querySelector("button")?.focus();
}

async function restore() {
  catalogLoading.value = true;
  error.value = "";
  try { await connect(null); }
  catch (cause) {
    connected.value = false;
    editingKey.value = true;
    platforms.value = [];
    retrySaved.value = true;
    error.value = describeError(cause);
  } finally {
    catalogLoading.value = false;
  }
}

function submitKey() {
  const value = key.value.trim();
  if (value) void run("connect", () => connect(value));
}

// Key from an import link, used once the window is idle.
const importedKey = ref<string | null>(null);
let stopImports = () => {};
watch([importedKey, busy, catalogLoading], () => {
  if (importedKey.value && !busy.value && !catalogLoading.value) void applyImportedKey();
});

async function applyImportedKey() {
  const value = importedKey.value;
  importedKey.value = null;
  if (!value) return;
  if (connected.value && !await window.confirm("用链接中的 API Key 替换当前连接？")) return;
  await back();
  editingKey.value = true;
  key.value = value;
  await run("connect", () => connect(value));
}

onMounted(async () => {
  if (!desktop) return;
  void restore();
  const stop = await watchImports(value => { importedKey.value = value; });
  if (active) stopImports = stop;
  else stop();
});
onUnmounted(() => { active = false; clearTimeout(timer); stopImports(); });

function setTask(next: SetupTask | null) {
  clearTimeout(timer);
  task.value = next;
  if (next?.status === "ready" && selected.value) {
    saved.value = true;
    selected.value.remembered = true;
    selected.value.canRestore = true;
  }
  if (!active || next?.status !== "running") return;
  const generation = viewGeneration;
  const nextView = task.value;
  timer = setTimeout(async () => {
    if (busy.value && pending.value !== "cancel") { setTask(next); return; }
    try {
      const current = await setup.snapshot(next.id);
      if (active && generation === viewGeneration && task.value === nextView) {
        error.value = "";
        setTask(current);
      }
    } catch (cause) {
      if (active && generation === viewGeneration && task.value === nextView) {
        error.value = describeError(cause);
        setTask(next);
      }
    }
  }, 500);
}

async function select(platform: Platform) {
  submittedAt.value = null;
  const generation = ++viewGeneration;
  readingPlatform.value = desktop && Boolean(platform.id);
  selected.value = platform;
  saved.value = false;
  key.value = "";
  error.value = "";
  notice.value = "";
  directory.value = null;
  setTask(null);
  await nextTick();
  title.value?.focus();
  if (!readingPlatform.value) return;
  try {
    const [hasKey, existing] = await Promise.all([setup.hasKey(platform.id), setup.task(platform)]);
    if (generation !== viewGeneration) return;
    saved.value = hasKey;
    setTask(existing);
  } catch (cause) {
    if (generation === viewGeneration) error.value = describeError(cause);
  } finally {
    if (generation === viewGeneration) {
      readingPlatform.value = false;
      await nextTick();
      if (document.activeElement === title.value || document.activeElement === document.body) {
        (input.value ?? title.value)?.focus();
      }
    }
  }
}

async function back() {
  submittedAt.value = null;
  const previous = selected.value;
  viewGeneration++;
  readingPlatform.value = false;
  setTask(null);
  selected.value = null;
  key.value = "";
  error.value = "";
  await nextTick();
  for (const button of cards.value?.querySelectorAll("button") ?? []) {
    if (button.dataset.family === previous?.family) { button.focus(); break; }
  }
}

async function paste() {
  await run("paste", async () => {
    try {
      const pasted = (await readText()).trim();
      if (pasted) key.value = pasted;
      else error.value = "剪贴板中没有文本。";
    }
    catch { error.value = "无法读取剪贴板，请在输入框中粘贴。"; }
  });
  await nextTick();
  input.value?.focus();
}

async function run(operation: Operation, action: () => Promise<void>) {
  if (busy.value) return;
  pending.value = operation;
  error.value = "";
  notice.value = "";
  try { await action(); }
  catch (cause) { error.value = describeError(cause); }
  finally { pending.value = null; }
}

async function start() {
  const platform = selected.value;
  if (!desktop || !platform?.available || busy.value || readingPlatform.value) return;
  submittedAt.value = Date.now();
  viewGeneration++;
  await run("start", async () => {
    setTask(await setup.start(platform));
    await nextTick();
    title.value?.focus();
  });
}

function taskAction(operation: "retry" | "cancel") {
  const id = task.value?.id;
  if (id && operation === "retry" && !busy.value) submittedAt.value = Date.now();
  if (id) void run(operation, async () => { setTask(await setup[operation](id)); });
}

function launch() {
  const id = task.value?.id;
  if (id) void run("launch", async () => { await setup.launch(id, directory.value); notice.value = "已打开客户端。"; });
}

function removeKey() {
  const platform = selected.value;
  if (!platform) return;
  void run("remove", async () => {
    if (!await window.confirm("移除此平台在本机保存的密钥？已安装的客户端会保留。")) return;
    await setup.removeKey(platform.id);
    platform.remembered = false;
    if (platform.id === "gemini") platform.canRestore = false;
    await back();
  });
}

function manageInstallation(operation: "forget" | "restoreConfig") {
  const platform = selected.value;
  const prompt = operation === "forget"
    ? "删除此客户端的安装记录？客户端、当前配置和还原备份会保留。"
    : "还原安装助手修改前的连接配置，并清除此客户端的安装记录和助手密钥？";
  if (!platform) return;
  void run(operation, async () => {
    if (!await window.confirm(prompt)) return;
    if (operation === "forget") {
      await setup.forgetInstallation(platform.id);
    } else {
      await setup.restoreConfig(platform.id);
      platform.canRestore = false;
      saved.value = false;
    }
    platform.remembered = false;
    platform.recordUnreadable = false;
    setTask(null);
    notice.value = operation === "forget" ? "已删除安装记录。" : "已还原连接配置。";
  });
}

async function replaceKey() {
  await back();
  editingKey.value = true;
  await nextTick();
  input.value?.focus();
}

function cancelReplace() {
  key.value = "";
  error.value = "";
  editingKey.value = false;
}
</script>

<template>
  <div class="setup-window">
    <header class="setup-header">
      <div class="brand">
        <span class="brand-mark"><BrandLogo aria-hidden="true" /></span>
        <div class="brand-copy"><strong>Token Matrix</strong><span class="header-caption">安装助手</span></div>
      </div>
      <div class="header-actions" role="group" aria-label="窗口操作">
        <button v-if="connected && !editingKey" type="button" class="header-action" title="更换 API Key"
          :disabled="busy || catalogLoading" @click="replaceKey">
          <svg viewBox="0 0 24 24" aria-hidden="true">
            <path d="M14.5 3.5a6 6 0 0 0-5.6 8.2L3 17.6V21h3.5v-2.5H9V16h2l1.9-1.9a6 6 0 1 0 1.6-10.6Z" />
            <circle cx="16.5" cy="7.5" r="1" />
          </svg>
          <span>更换 API Key</span>
        </button>
        <button v-if="desktop" type="button" class="header-action" title="问题反馈" @click="feedback?.open()">
          <svg viewBox="0 0 24 24" aria-hidden="true">
            <path d="M7 4.5h10A3.5 3.5 0 0 1 20.5 8v6a3.5 3.5 0 0 1-3.5 3.5h-6L5.5 21v-4A3.5 3.5 0 0 1 3.5 14V8A3.5 3.5 0 0 1 7 4.5Z" />
            <path d="M8 9h8m-8 4h5" />
          </svg>
          <span>问题反馈</span>
        </button>
        <ThemeSwitch />
      </div>
    </header>
    <FeedbackDialog v-if="desktop" ref="feedback" :platform="selected?.id || null" :family="selected?.family ?? null" :connected="connected"
      :stage="feedbackStage" :since="installSince" />
    <p v-if="longWait" class="feedback" role="status">安装已持续 10 分钟，可提交诊断信息。
      <button class="link" @click="feedback?.open()">反馈安装问题</button>
    </p>

    <main class="setup-main" :class="{ 'is-picker': !selected }">
      <section v-if="editingKey" class="connection-panel config-body" aria-labelledby="connect-title">
        <h1 id="connect-title">{{ connected ? '更换 API Key' : '连接 Token Matrix' }}</h1>
        <p v-if="catalogLoading" class="feedback" role="status"><span class="spinner"></span>正在检查已保存的密钥…</p>
        <form v-else class="key-form" @submit.prevent="submitKey">
          <label for="api-key">API Key</label>
          <div class="key-row">
            <input id="api-key" ref="input" v-model="key" type="password" maxlength="4096" autocomplete="off"
              spellcheck="false" placeholder="输入 Token Matrix API Key" :disabled="busy || !desktop" aria-describedby="key-help" />
            <ActionButton type="button" class="paste" :loading="pending === 'paste'" pending-label="正在粘贴"
              :disabled="busy || !desktop" @click="paste">粘贴</ActionButton>
          </div>
          <small id="key-help">验证后，密钥将保存在系统密钥库中，用于安装和发送反馈。</small>
          <p v-if="!desktop" class="feedback" role="status">请在桌面客户端中继续安装。</p>
          <p v-if="error" role="alert" class="error">{{ error }}</p>
          <div class="actions">
            <ActionButton class="primary" type="submit" :disabled="busy || !desktop || !key.trim()"
              :loading="pending === 'connect'" pending-label="正在验证密钥">连接并查看平台 <span aria-hidden="true">→</span></ActionButton>
            <button v-if="retrySaved" class="link" type="button" :disabled="busy" @click="restore">重试已保存的密钥</button>
            <button v-if="connected" class="link" type="button" :disabled="busy" @click="cancelReplace">取消更换</button>
          </div>
        </form>
      </section>
      <section v-else-if="!selected" aria-label="平台目录">
        <div ref="cards" class="platforms" :aria-busy="catalogLoading">
          <button v-for="platform in platforms" :key="platform.family" class="platform-card"
            :data-platform="platform.id" :data-family="platform.family" :data-kind="platform.kind"
            :disabled="catalogLoading" @click="select(platform)">
            <span class="platform-art" aria-hidden="true">
              <img v-if="covers[platform.family]" :src="covers[platform.family]" alt="" width="720" height="489" />
              <PlatformMark v-else :platform="platform.family" />
            </span>
            <span class="platform-copy">
              <span class="platform-name">{{ platform.familyName }}</span>
              <small>{{ toolLabel(platform) }}</small>
              <small v-if="platform.remembered">已安装</small>
            </span>
            <span class="card-arrow" aria-hidden="true">→</span>
          </button>
        </div>
        <p v-if="catalogLoading" class="feedback" role="status"><span class="spinner" aria-hidden="true"></span>正在读取安装信息…</p>
        <div v-else-if="catalogMessage" class="feedback">
          <span role="status">{{ catalogMessage }}</span>
          <button v-if="catalogCanRetry" class="link" @click="restore">重试</button>
        </div>
        <p v-else-if="!platforms.length" class="feedback" role="status">当前密钥没有匹配的安装平台，可更换 API Key。</p>
      </section>

      <section v-else class="detail-view">
        <button class="back link" :disabled="busy" @click="back"><span aria-hidden="true">←</span> {{ task ? '返回平台选择' : '重选平台' }}</button>
        <div class="config-panel" :data-platform="selected.id">
          <div class="config-platform">
            <div class="config-cover" aria-hidden="true">
              <img v-if="covers[selected.family]" :src="covers[selected.family]" alt="" />
              <PlatformMark v-else :platform="selected.family" />
            </div>
            <div class="config-identity">
              <span class="config-name">{{ selected.familyName }}</span>
              <small>{{ toolLabel(selected) }}</small>
            </div>
          </div>
          <div v-if="!task" class="config-body">
            <h1 ref="title" tabindex="-1">连接配置</h1>
            <p v-if="readingPlatform" class="feedback" role="status"><span class="spinner" aria-hidden="true"></span>正在读取平台状态…</p>
            <div v-else class="key-form">
              <p>将复用已有客户端，按需安装或升级，并更新它的用户连接配置。验证会消耗少量模型额度。</p>
              <p v-if="selected.available && selected.skillSource === 'local'" class="feedback" role="status">开发模式，已选用本地 Skill。</p>
              <p v-if="!selected.available" class="feedback" role="status">{{ selected.unavailableReason || "暂未提供适用于此设备的安装方案。" }}</p>
              <p v-if="error" class="error" role="alert">{{ error }}</p>
              <p v-if="notice" class="feedback" role="status">{{ notice }}</p>
              <ActionButton class="primary" :disabled="busy || !selected.available" :loading="pending === 'start'"
                pending-label="正在准备安装" @click="start">开始安装 <span aria-hidden="true">→</span></ActionButton>
              <ActionButton v-if="saved" class="link" :disabled="busy" :loading="pending === 'remove'"
                pending-label="正在移除密钥" @click="removeKey">移除此客户端密钥</ActionButton>
              <ActionButton v-if="selected.canRestore" class="link" :disabled="busy" :loading="pending === 'restoreConfig'"
                pending-label="正在还原" @click="manageInstallation('restoreConfig')">还原连接配置</ActionButton>
              <button v-if="selected.recordUnreadable" class="link" :disabled="busy" @click="manageInstallation('forget')">删除安装记录</button>
            </div>
          </div>
          <div v-else class="config-body task-body">
            <div class="task-heading">
              <h1 ref="title" tabindex="-1">{{ ready ? '准备就绪' : task.status === 'cancelled' ? '已取消' : stopped ? '准备未完成' : phaseTitle }}</h1>
              <svg v-if="ready" class="ready-check" viewBox="0 0 24 24" fill="none" aria-hidden="true"><path d="m6 12 4 4 8-8" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" /></svg>
            </div>
            <p class="task-message" role="status">{{ task.installed && stopped ? '已安装，连接未完成。' : '' }}{{ task.message }}</p>
            <div v-if="transfer" class="download">
              <progress v-if="transfer.total" :value="transfer.bytes" :max="transfer.total" aria-label="下载进度"></progress>
              <small>已下载 {{ Math.floor(transfer.bytes / 1024).toLocaleString() }} KB<span v-if="transfer.total"> · {{ Math.min(100, Math.floor(100 * transfer.bytes / transfer.total)) }}%</span></small>
            </div>
            <p v-if="error" class="error" role="alert">{{ error }}</p>
            <div class="actions task-actions">
              <ActionButton v-if="ready" class="primary" :disabled="busy" :loading="pending === 'launch'"
                pending-label="正在打开客户端" @click="launch">开始使用 <span aria-hidden="true">↗</span></ActionButton>
              <template v-else-if="stopped">
                <ActionButton v-if="task.canRetry" class="primary" :disabled="busy" :loading="pending === 'retry'"
                  pending-label="正在重试" @click="taskAction('retry')">重试</ActionButton>
                <button class="link" :disabled="busy" @click="replaceKey">返回密钥页</button>
                <button v-if="selected.canRestore" class="link" :disabled="busy" @click="manageInstallation('restoreConfig')">还原连接配置</button>
                <button v-if="selected.remembered" class="link" :disabled="busy" @click="manageInstallation('forget')">删除安装记录</button>
              </template>
              <ActionButton v-else class="secondary cancel-task" :disabled="busy" :loading="pending === 'cancel'"
                pending-label="正在取消" @click="taskAction('cancel')">取消任务</ActionButton>
            </div>
            <p v-if="notice" role="status" class="feedback">{{ notice }}</p>
          </div>
          <ol v-if="task && !ready" class="task-steps" aria-label="安装阶段">
            <li v-for="(phase, i) in phases" :key="phase.id"
              :class="{ complete: i < step && !skipped(i) }" :aria-current="i === step ? 'step' : undefined"
              :aria-label="skipped(i) ? phase.name + '（已跳过）' : undefined" :title="skipped(i) ? '已跳过' : undefined">
              <span class="step-node" aria-hidden="true">
                <span v-if="i === step && !stopped" class="spinner"></span>
                <template v-else-if="i === step && stopped">{{ task.status === 'failed' ? '!' : '−' }}</template>
                <template v-else-if="skipped(i)">−</template>
                <template v-else>{{ i < step ? '✓' : i + 1 }}</template>
              </span>
              {{ phase.name }}
            </li>
          </ol>
          <details v-if="ready" class="settings">
              <summary>
                <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" aria-hidden="true"><path d="M3 7h5m4 0h9M3 17h10m4 0h4"/><circle cx="10" cy="7" r="2"/><circle cx="15" cy="17" r="2"/></svg>
                客户端管理
              </summary>
              <div class="settings-actions">
                <ActionButton class="link" :disabled="busy" :loading="pending === 'directory'" pending-label="正在选择目录"
                  @click="run('directory', async () => { directory = await setup.chooseDirectory() ?? directory; })">
                  <svg viewBox="0 0 24 24" aria-hidden="true"><path d="M3 7V5h7l2 3h9v11H3z" /></svg>选择项目目录
                </ActionButton>
                <small v-if="directory" class="path">{{ directory }}</small>
                <button v-if="selected.available" class="link" :disabled="busy" @click="start">重新配置客户端</button>
                <ActionButton v-if="selected.canRestore" class="link" :disabled="busy" :loading="pending === 'restoreConfig'"
                  pending-label="正在还原" @click="manageInstallation('restoreConfig')">还原连接配置</ActionButton>
                <ActionButton class="link" :disabled="busy" :loading="pending === 'forget'"
                  pending-label="正在删除" @click="manageInstallation('forget')">删除安装记录</ActionButton>
                <button class="link" :disabled="busy" @click="replaceKey">
                  <svg viewBox="0 0 24 24" aria-hidden="true"><circle cx="8" cy="9" r="4"/><path d="m11 12 8 8 2-2-2-2 1-1-2-2"/></svg>更换密钥
                </button>
                <ActionButton class="link remove-key" :disabled="busy" :loading="pending === 'remove'"
                  pending-label="正在移除密钥" @click="removeKey">
                  <svg viewBox="0 0 24 24" aria-hidden="true"><path d="M4 7h16M9 7V4h6v3M6 7l1 13h10l1-13M10 10v7m4-7v7"/></svg>移除此客户端密钥
                </ActionButton>
              </div>
          </details>
        </div>
      </section>
    </main>
  </div>
</template>
