#!/usr/bin/env node
/**
 * Read-only environment diagnosis: what is present, what is broken,
 * and the exact fix for each problem. Never modifies anything —
 * `npm run setup` is the repair path.
 *
 * Usage: npm run doctor   (exit 1 if anything is broken)
 */
import { runAllChecks } from "./lib/checks.mjs";

const checks = runAllChecks();
console.log("instant-yt doctor\n");
for (const check of checks) {
  console.log(`${check.ok ? "✓" : "✗"} ${check.label} — ${check.detail}`);
  if (!check.ok && check.fix) console.log(`    fix: ${check.fix}`);
}
const broken = checks.filter((c) => !c.ok);
console.log(
  broken.length
    ? `\n${broken.length} problem(s) found. Run \`npm run setup\` to repair what it can automatically.`
    : "\nAll checks passed. Run `npm run tauri dev`.",
);
process.exitCode = broken.length ? 1 : 0;
