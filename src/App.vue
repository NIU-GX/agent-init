<script setup lang="ts">
import { computed, nextTick, onMounted, onUnmounted, ref } from "vue";
import BrandLogo from "./BrandLogo.vue";
import { describeError, phases, platformCards, setup, type Platform, type SetupTask } from "./setup";
import "./style.css";

const desktop = setup.desktop();
const brands: Record<string, { company: string; mark: string }> = {
  codex: { company: "OpenAI", mark: "›_" },
  claude: { company: "Anthropic", mark: "✳" },
  gemini: { company: "Google", mark: "✦" },
};
const platforms = ref(platformCards);
const catalogMessage = ref("");
const catalogCanRetry = ref(true);
const catalogLoading = ref(desktop);
const selected = ref<Platform | null>(null);
const saved = ref(false);
const key = ref("");
const error = ref("");
const notice = ref("");
const busy = ref(false);
const task = ref<SetupTask | null>(null);
const directory = ref<string | null>(null);
const input = ref<HTMLInputElement | null>(null);
const title = ref<HTMLElement | null>(null);
const cards = ref<HTMLElement | null>(null);
const step = computed(() => phases.findIndex(phase => phase.id === task.value?.phase));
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
    if (busy.value) { setTask(next); return; }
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
  selected.value = platform;
  saved.value = false;
  key.value = "";
  error.value = "";
  notice.value = "";
  directory.value = null;
  setTask(null);
  await nextTick();
  (input.value ?? title.value)?.focus();
  if (!desktop || !platform.available) return;
  try {
    const [hasKey, existing] = await Promise.all([setup.hasKey(platform.id), setup.task(platform.id)]);
    if (generation !== viewGeneration || busy.value || task.value) return;
    saved.value = hasKey;
    setTask(existing);
  } catch (cause) {
    if (generation === viewGeneration && !busy.value && !task.value) error.value = describeError(cause);
  }
}

async function back() {
  const previous = selected.value?.id;
  viewGeneration++;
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
  const generation = viewGeneration;
  try {
    const value = await navigator.clipboard.readText();
    if (generation === viewGeneration && !busy.value) key.value = value;
  } catch {
    if (generation === viewGeneration) error.value = "无法读取剪贴板，请在输入框中粘贴。";
  }
  if (generation === viewGeneration) input.value?.focus();
}

async function run(action: () => Promise<void>) {
  if (busy.value) return;
  busy.value = true;
  error.value = "";
  notice.value = "";
  try { await action(); }
  catch (cause) { error.value = describeError(cause); }
  finally { busy.value = false; }
}

async function start(useSaved = false) {
  const platform = selected.value;
  if (!desktop || !platform?.available || busy.value) return;
  const value = useSaved ? null : key.value.trim();
  if (!useSaved && !value) { error.value = "请先粘贴密钥。"; input.value?.focus(); return; }
  viewGeneration++;
  key.value = "";
  await run(async () => {
    setTask(await setup.start(platform.id, value));
    await nextTick();
    title.value?.focus();
  });
}

function taskAction(action: (id: string) => Promise<SetupTask>) {
  const id = task.value?.id;
  if (id) void run(async () => { setTask(await action(id)); });
}

function launch() {
  const id = task.value?.id;
  if (id) void run(async () => { await setup.launch(id, directory.value); notice.value = "已打开客户端。"; });
}

function removeKey() {
  const platform = selected.value;
  if (!platform || !window.confirm("移除此平台在本机保存的密钥？已安装的客户端会保留。")) return;
  void run(async () => {
    await setup.removeKey(platform.id);
    await back();
    notice.value = "已移除本机密钥。";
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
      <div class="brand"><BrandLogo /> <strong>Token Matrix</strong></div>
      <span class="header-divider" aria-hidden="true"></span><span class="caption">安装助手</span>
    </header>
    <main class="setup-main">
      <p v-if="notice" role="status" class="feedback">{{ notice }}</p>
      <section v-if="!selected">
        <div class="step-label">第 1 步 / 共 2 步</div>
        <h1>你想安装哪个平台？</h1>
        <p class="intro">选一个开始。下载、安装和配置都由助手完成。</p>
        <p v-if="!desktop" class="feedback" role="status">请在桌面客户端中继续安装。</p>
        <p v-else-if="catalogLoading" class="feedback" role="status">正在读取安装信息…</p>
        <div v-else-if="catalogMessage" class="feedback catalog-feedback">
          <span role="status">{{ catalogMessage }}</span><button v-if="catalogCanRetry" class="link" @click="refresh">重试</button>
        </div>
        <div ref="cards" class="platforms" aria-label="选择平台">
          <button v-for="platform in platforms" :key="platform.id" class="platform-card"
            :class="brands[platform.id] ? platform.id : 'generic'" :data-platform="platform.id"
            :disabled="catalogLoading" @click="select(platform)">
            <span class="platform-art" aria-hidden="true"><span>{{ brands[platform.id]?.mark ?? '◇' }}</span></span>
            <span class="platform-copy">
              <small v-if="brands[platform.id]">{{ brands[platform.id]?.company }}</small>
              <strong>{{ platform.name }}</strong><span class="arrow" aria-hidden="true">↗</span>
            </span>
          </button>
        </div>
      </section>

      <section v-else>
        <button class="link back" :disabled="busy" @click="back">← {{ task ? '返回平台选择' : '重选平台' }}</button>
        <template v-if="!task">
          <div class="step-label">第 2 步 / 共 2 步</div>
          <h1 ref="title" tabindex="-1">为 {{ selected.name }} 填入密钥</h1>
          <p class="intro">使用 Token Matrix API Key 连接所选平台。</p>
          <p v-if="!desktop || !selected.available" class="feedback" role="status">
            {{ desktop ? '暂未提供适用于此设备的安装方案。' : '请在桌面客户端中继续安装。' }}
          </p>
          <form class="key-form" @submit.prevent="start()">
            <label for="api-key">API Key</label>
            <div class="key-row">
              <input id="api-key" ref="input" v-model="key" type="password" maxlength="4096"
                autocomplete="off" spellcheck="false" placeholder="粘贴你的 API Key"
                :disabled="busy || !desktop || !selected.available" aria-describedby="key-help" />
              <button type="button" class="secondary" :disabled="busy || !desktop || !selected.available" @click="paste">粘贴</button>
            </div>
            <small id="key-help">安装会自动配置并验证连接，验证可能消耗少量额度。</small>
            <p v-if="error" class="error" role="alert">{{ error }}</p>
            <div class="actions">
              <button class="primary" :disabled="busy || !desktop || !selected.available">{{ busy ? '正在验证…' : '开始安装 →' }}</button>
              <button v-if="saved && !key" type="button" class="secondary" :disabled="busy" @click="start(true)">使用已保存的密钥</button>
            </div>
            <button v-if="saved" type="button" class="link" :disabled="busy" @click="removeKey">移除本机密钥</button>
          </form>
        </template>

        <template v-else>
          <div class="step-label">自动安装</div>
          <h1 ref="title" tabindex="-1">{{ ready ? selected.name + ' 准备好了' : stopped ? selected.name + ' 准备未完成' : '正在准备 ' + selected.name }}</h1>
          <p class="intro" role="status">{{ task.installed && stopped ? '已安装，连接未完成。' : '' }}{{ task.message }}</p>
          <ol v-if="!ready" class="phases">
            <li v-for="(phase, i) in phases" :key="phase.id" :aria-current="i === step ? 'step' : undefined">
              <span>{{ i < step ? '✓' : i + 1 }}</span>{{ phase.name }}
            </li>
          </ol>
          <template v-if="task.phase === 'download' && task.downloaded !== undefined && task.status === 'running'">
            <progress v-if="task.total && task.total > 0" :value="task.downloaded" :max="task.total" aria-label="下载进度"></progress>
            <p class="caption">已下载 {{ Math.floor(task.downloaded / 1024).toLocaleString() }} KB</p>
          </template>
          <p v-if="error" class="error" role="alert">{{ error }}</p>
          <div class="actions task-actions">
            <template v-if="ready">
              <button class="primary" :disabled="busy" @click="launch">开始使用 ↗</button>
              <button class="link" :disabled="busy" @click="run(async () => { directory = await setup.chooseDirectory() ?? directory; })">选择项目目录</button>
              <button class="link" :disabled="busy" @click="replaceKey">更换密钥</button>
              <button class="link" :disabled="busy" @click="removeKey">移除本机密钥</button>
            </template>
            <template v-else-if="stopped">
              <button v-if="task.canRetry" class="primary" :disabled="busy" @click="taskAction(setup.retry)">重试</button>
              <button class="link" :disabled="busy" @click="replaceKey">返回密钥页</button>
            </template>
            <button v-else class="link" :disabled="busy" @click="taskAction(setup.cancel)">取消任务</button>
          </div>
          <p v-if="ready && directory" class="caption">{{ directory }}</p>
        </template>
      </section>
    </main>
    <footer class="setup-footer">Windows · macOS · Linux</footer>
  </div>
</template>
