import { readFile } from "node:fs/promises";
import { validateLaunch } from "./connection.mjs";

try {
  const context = JSON.parse(await readFile("setup-context.json", "utf8"));
  const verified = await new Response(Bun.stdin.stream()).json();
  await validateLaunch(context, verified);
} catch {
  process.exitCode = 1;
}
