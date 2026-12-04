import { validateLaunch } from "./connection.mjs";

try {
  const { context, verified } = await new Response(Bun.stdin.stream()).json();
  await validateLaunch(context, verified);
} catch {
  process.exitCode = 1;
}
