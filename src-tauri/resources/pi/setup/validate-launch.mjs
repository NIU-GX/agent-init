import { validateLaunch } from "./connection.mjs";

try {
  const { context, verified, keyHash } = await new Response(Bun.stdin.stream()).json();
  await validateLaunch(context, verified, keyHash);
} catch {
  process.exitCode = 1;
}
