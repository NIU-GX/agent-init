<script setup lang="ts">
defineProps<{ platform: string }>();
</script>

<template>
  <svg class="platform-mark" viewBox="0 0 40 40" fill="currentColor" aria-hidden="true">
    <g v-if="platform === 'codex'" fill="none" stroke="currentColor" stroke-width="2.4" stroke-linecap="round" stroke-linejoin="round">
      <rect x="4" y="7" width="32" height="26" rx="6" />
      <path d="m11 15 5 5-5 5m9 0h7" />
    </g>
    <path v-else-if="platform === 'claude'" transform="translate(2 2) scale(.36)"
      d="m48 1 6-1v34L65 5l7 3-11 29 21-23 6 6-22 22 32-10 2 8-33 8 29 5-1 8-31-6 22 20-6 7-21-20 9 32-8 3-7-33-5 36-8-1 5-35-18 27-7-5 20-26-30 15-4-8 31-13H1v-8l36 2-28-17 4-7 28 17-16-29 7-4 15 29z" />
    <path v-else-if="platform === 'gemini'" d="M19 4Q21 18 35 20Q21 22 19 36Q17 22 3 20Q17 18 19 4ZM32 2Q33 7 38 8Q33 9 32 14Q31 9 26 8Q31 7 32 2Z" />
    <path v-else d="m20 4 16 16-16 16L4 20z" fill="none" stroke="currentColor" stroke-width="2" />
  </svg>
</template>
