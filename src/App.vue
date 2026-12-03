<script setup lang="ts">
import { computed, nextTick, onMounted, onUnmounted, ref } from "vue";
import BrandLogo from "./BrandLogo.vue";
import PlatformMark from "./PlatformMark.vue";
import ThemeSwitch from "./ThemeSwitch.vue";
import ActionButton from "./ActionButton.vue";
import { readText } from "@tauri-apps/plugin-clipboard-manager";
import codexCover from "./assets/platforms/codex.webp";
import claudeCover from "./assets/platforms/claude.webp";
import geminiCover from "./assets/platforms/gemini.webp";
import { describeError, phases, platformCards, setup, type Platform, type SetupTask } from "./setup";
import "./style.css";

const desktop = setup.desktop();
const brands: Record<string, { company: string; cover: string }> = {
  codex: { company: "OpenAI", cover: codexCover },
  claude: { company: "Anthropic", cover: claudeCover },
  gemini: { company: "Google", cover: geminiCover },
};
type Operation = "start" | "saved" | "paste" | "retry" | "cancel" | "launch" | "directory" | "remove";
const platforms = ref(platformCards);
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
const stopped = computed(() => task.value?.status === "failed" || task.value?.status === "cancelled");
let timer: ReturnType<typeof setTimeout> | undefined;
let active = true;
let viewGeneration = 0;

async function refresh() {
  catalogLoading.value = true;
  catalogMessage.value = "";
  catalogCanRetry.value = true;
  try {
    const result = await setup.catalog();
    platforms.value = result.platforms;
    catalogMessage.value = result.message ?? "";
    catalogCanRetry.value = result.canRetry ?? true;
  } catch (cause) {
    catalogMessage.value = describeError(cause);
  } finally {
    catalogLoading.value = false;
  }
}

onMounted(() => { if (desktop) void refresh(); });
onUnmounted(() => { active = false; clearTimeout(timer); });

function setTask(next: SetupTask | null) {
  clearTimeout(timer);
  task.value = next;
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
  const generation = ++viewGeneration;
  readingPlatform.value = desktop && platform.available;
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
    const [hasKey, existing] = await Promise.all([setup.hasKey(platform.id), setup.task(platform.id)]);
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
  const previous = selected.value?.id;
  viewGeneration++;
  readingPlatform.value = false;
  setTask(null);
  selected.value = null;
  key.value = "";
  error.value = "";
  await nextTick();
  for (const button of cards.value?.querySelectorAll("button") ?? []) {
    if (button.dataset.platform === previous) { button.focus(); break; }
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

async function start(useSaved = false) {
  const platform = selected.value;
  if (!desktop || !platform?.available || busy.value || readingPlatform.value) return;
  const value = useSaved ? null : key.value.trim();
  if (!useSaved && !value) { error.value = "请先粘贴密钥。"; input.value?.focus(); return; }
  viewGeneration++;
  key.value = "";
  await run(useSaved ? "saved" : "start", async () => {
    setTask(await setup.start(platform.id, value));
    await nextTick();
    title.value?.focus();
  });
}

function taskAction(operation: "retry" | "cancel") {
  const id = task.value?.id;
  if (id) void run(operation, async () => { setTask(await setup[operation](id)); });
}

function launch() {
  const id = task.value?.id;
  if (id) void run("launch", async () => { await setup.launch(id, directory.value); notice.value = "已打开客户端。"; });
}

function removeKey() {
  const platform = selected.value;
  if (!platform || !window.confirm("移除此平台在本机保存的密钥？已安装的客户端会保留。")) return;
  void run("remove", async () => {
    await setup.removeKey(platform.id);
    await back();
  });
}

function replaceKey() {
  setTask(null);
  saved.value = true;
  error.value = "";
  notice.value = "";
  void nextTick(() => input.value?.focus());
}
</script>

<template>
  <div class="setup-window">
    <header class="setup-header">
      <div class="brand"><BrandLogo aria-hidden="true" /><strong>Token Matrix</strong><span class="header-caption">安装助手</span></div>
      <ThemeSwitch />
    </header>

    <main class="setup-main" :class="{ 'is-picker': !selected }">
      <section v-if="!selected" aria-label="平台目录">
        <div ref="cards" class="platforms" :aria-busy="catalogLoading">
          <button v-for="platform in platforms" :key="platform.id" class="platform-card"
            :data-platform="platform.id" :disabled="catalogLoading" @click="select(platform)">
            <span class="platform-art" aria-hidden="true">
              <img v-if="brands[platform.id]" :src="brands[platform.id]!.cover" alt="" width="720" height="489" />
              <PlatformMark v-else :platform="platform.id" />
            </span>
            <span class="platform-copy">
              <span class="platform-name">{{ platform.name }}</span>
              <small v-if="brands[platform.id]">{{ brands[platform.id]!.company }}</small>
            </span>
            <span class="card-arrow" aria-hidden="true">→</span>
          </button>
        </div>
        <p v-if="catalogLoading" class="feedback" role="status"><span class="spinner" aria-hidden="true"></span>正在读取安装信息…</p>
        <div v-else-if="catalogMessage" class="feedback">
          <span role="status">{{ catalogMessage }}</span>
          <button v-if="catalogCanRetry" class="link" @click="refresh">重试</button>
        </div>
        <p v-else-if="!desktop" class="feedback" role="status"><span class="info-mark" aria-hidden="true">i</span>请在桌面客户端中继续安装。</p>
      </section>

      <section v-else class="detail-view">
        <button class="back link" :disabled="busy" @click="back"><span aria-hidden="true">←</span> {{ task ? '返回平台选择' : '重选平台' }}</button>
        <div class="config-panel" :data-platform="selected.id">
          <div class="config-platform">
            <div class="config-cover" aria-hidden="true">
              <img v-if="brands[selected.id]" :src="brands[selected.id]!.cover" alt="" />
              <PlatformMark v-else :platform="selected.id" />
            </div>
            <div class="config-identity">
              <span class="config-name">{{ selected.name }}</span>
              <small v-if="brands[selected.id]">{{ brands[selected.id]!.company }}</small>
            </div>
          </div>
          <div v-if="!task" class="config-body">
            <h1 ref="title" tabindex="-1">连接配置</h1>
            <p v-if="readingPlatform" class="feedback" role="status"><span class="spinner" aria-hidden="true"></span>正在读取平台状态…</p>
            <form v-else class="key-form" @submit.prevent="start()">
              <label for="api-key">API Key</label>
              <div class="key-row">
                <input id="api-key" ref="input" v-model="key" type="password" maxlength="4096"
                  autocomplete="off" spellcheck="false" placeholder="输入 Token Matrix 密钥"
                  :disabled="busy || !desktop || !selected.available" aria-describedby="key-help" />
                <ActionButton type="button" class="paste" :loading="pending === 'paste'" pending-label="正在粘贴"
                  :disabled="busy || !desktop || !selected.available" @click="paste">粘贴</ActionButton>
              </div>
              <small id="key-help">将复用已有客户端，按需安装或升级，并更新它的用户连接配置。验证会消耗少量模型额度。</small>
              <p v-if="!desktop || !selected.available" class="feedback" role="status">
                {{ desktop ? '暂未提供适用于此设备的安装方案。' : '请在桌面客户端中继续安装。' }}
              </p>
              <p v-if="error" class="error" role="alert">{{ error }}</p>
              <div class="actions">
                <ActionButton type="submit" class="primary" :disabled="busy || !desktop || !selected.available"
                  :loading="pending === 'start'" pending-label="正在验证密钥">开始安装 <span aria-hidden="true">→</span></ActionButton>
                <ActionButton v-if="saved && !key" type="button" class="secondary" :disabled="busy"
                  :loading="pending === 'saved'" pending-label="正在验证已保存的密钥" @click="start(true)">使用已保存的密钥</ActionButton>
              </div>
              <ActionButton v-if="saved" type="button" class="link" :disabled="busy" :loading="pending === 'remove'"
                pending-label="正在移除密钥" @click="removeKey">移除本机密钥</ActionButton>
            </form>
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
                目录与密钥设置
              </summary>
              <div class="settings-actions">
                <ActionButton class="link" :disabled="busy" :loading="pending === 'directory'" pending-label="正在选择目录"
                  @click="run('directory', async () => { directory = await setup.chooseDirectory() ?? directory; })">
                  <svg viewBox="0 0 24 24" aria-hidden="true"><path d="M3 7V5h7l2 3h9v11H3z" /></svg>选择项目目录
                </ActionButton>
                <small v-if="directory" class="path">{{ directory }}</small>
                <button class="link" :disabled="busy" @click="replaceKey">
                  <svg viewBox="0 0 24 24" aria-hidden="true"><circle cx="8" cy="9" r="4"/><path d="m11 12 8 8 2-2-2-2 1-1-2-2"/></svg>更换密钥
                </button>
                <ActionButton class="link remove-key" :disabled="busy" :loading="pending === 'remove'"
                  pending-label="正在移除密钥" @click="removeKey">
                  <svg viewBox="0 0 24 24" aria-hidden="true"><path d="M4 7h16M9 7V4h6v3M6 7l1 13h10l1-13M10 10v7m4-7v7"/></svg>移除本机密钥
                </ActionButton>
              </div>
          </details>
        </div>
      </section>
    </main>
  </div>
</template>
