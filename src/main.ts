import { isTauri } from "@tauri-apps/api/core";
import { createApp } from "vue";
import App from "./App.vue";

if (isTauri()) {
  window.addEventListener("contextmenu", (event) => event.preventDefault(), true);
  window.addEventListener("keydown", (event) => {
    if (event.key === "F12") event.preventDefault();
  }, true);
}

createApp(App).mount("#app");
