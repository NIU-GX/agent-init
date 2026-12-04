<script setup lang="ts">
import { ref } from "vue";
import { describeError, setup } from "./setup";
import ActionButton from "./ActionButton.vue";

const props = defineProps<{ platform: string | null; family: string | null; connected: boolean; stage: string; since: number | null }>();
const dialog = ref<HTMLDialogElement | null>(null);
const path = ref("");
const description = ref("");
const choices = ["密钥与权限", "平台识别", "下载与安装", "客户端连接", "其他"];
const categories = ref<string[]>([]);
const pending = ref(false);
const error = ref("");
const receipt = ref("");

function open() {
  if (dialog.value?.open) return;
  error.value = "";
  receipt.value = "";
  dialog.value?.showModal();
  void setup.logPath().then(value => { path.value = value; })
    .catch(() => { path.value = "请在应用数据目录中查找 logs/setup.log。"; });
}
function reset() {
  categories.value = [];
  description.value = "";
}
async function send() {
  if (pending.value || receipt.value) return;
  pending.value = true;
  error.value = "";
  try {
    receipt.value = await setup.sendFeedback({
      platform: props.platform, family: props.family, categories: [...categories.value], description: description.value, stage: props.stage,
      elapsedSeconds: props.since ? Math.max(0, Math.floor((Date.now() - props.since) / 1000)) : null,
    });
    reset();
  } catch (cause) {
    error.value = describeError(cause);
  } finally {
    pending.value = false;
  }
}
defineExpose({ open });
</script>

<template>
  <dialog ref="dialog" class="report-dialog" aria-labelledby="report-title" @close="reset" @cancel="pending && $event.preventDefault()">
    <h2 id="report-title">问题反馈</h2>
    <p v-if="receipt" role="status">反馈已送达。反馈编号 <strong>{{ receipt }}</strong></p>
    <form v-else @submit.prevent="send">
      <p>发送给 Token Matrix 支持团队的内容包括系统与架构、应用版本、所选平台与工具、安装状态、已选模型和本次运行的最近日志。API Key 仅用于鉴权。</p>
      <fieldset class="report-types" :disabled="pending">
        <legend>问题类型（可多选）</legend>
        <label v-for="choice in choices" :key="choice"><input v-model="categories" type="checkbox" :value="choice" />{{ choice }}</label>
      </fieldset>
      <label>问题描述（可选）<textarea v-model="description" maxlength="1000" rows="3" :disabled="pending" /></label>
      <details v-if="path"><summary>查看本机日志位置</summary><p class="log-path">{{ path }}</p></details>
      <p v-if="error" role="alert" class="error">{{ error }}</p>
      <p v-if="!connected" role="status">连接 API Key 后即可发送反馈。</p>
      <div class="actions">
        <ActionButton class="primary" type="submit" :disabled="!connected" :loading="pending" pending-label="正在发送">发送反馈</ActionButton>
        <button class="link" type="button" :disabled="pending" @click="dialog?.close()">取消</button>
      </div>
    </form>
    <button v-if="receipt" class="primary" @click="dialog?.close()">关闭</button>
  </dialog>
</template>
