<script setup lang="ts">
defineProps<{ loading: boolean; pendingLabel: string; disabled?: boolean }>();
</script>

<template>
  <button :disabled="disabled || loading" :aria-busy="loading || undefined">
    <template v-if="loading"><span class="spinner" aria-hidden="true"></span>{{ pendingLabel }}</template>
    <slot v-else />
  </button>
</template>
