import { appendFileSync } from "node:fs";
import { discoverPlatforms } from "../../src-tauri/resources/pi/setup/bootstrap.mjs";

const key = process.env.TOKEN_MATRIX_E2E_KEY?.trim();
if (!key) throw Error("缺少 TOKEN_MATRIX_E2E_KEY");
const response = await fetch("https://token-matrix.com/v1/models", {
  headers: { Authorization: `Bearer ${key}` },
  redirect: "error",
  signal: AbortSignal.timeout(15000),
});
if (!response.ok) throw Error(`读取线上模型目录失败，HTTP ${response.status}`);
const { data } = await response.json();
const platforms = Array.isArray(data) && data.length === 0 ? [] : discoverPlatforms(data);
const catalog = Object.fromEntries(platforms.map(({ family, tools }) => [family, tools]));
appendFileSync(process.env.GITHUB_OUTPUT, `catalog=${JSON.stringify(catalog)}\n`);
