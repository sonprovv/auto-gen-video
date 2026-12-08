// Runs a command with the project-local toolchain in front of PATH, for this
// process only: tools/llvm-mingw/bin (windres for the app icon) and
// ~/.cargo/bin (rustup is not on PATH by default). Nothing global changes.
// Usage: node scripts/with-toolchain.mjs <command> [args...]
import { spawn } from "node:child_process";
import { existsSync } from "node:fs";
import { homedir } from "node:os";
import { delimiter, dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const root = dirname(dirname(fileURLToPath(import.meta.url)));
const extra = [join(root, "tools", "llvm-mingw", "bin"), join(homedir(), ".cargo", "bin")].filter(existsSync);

const env = { ...process.env };
const key = Object.keys(env).find((k) => k.toUpperCase() === "PATH") ?? "PATH";
env[key] = [...extra, env[key] ?? ""].join(delimiter);

const [cmd, ...args] = process.argv.slice(2);
if (!cmd) {
  console.error("usage: node scripts/with-toolchain.mjs <command> [args...]");
  process.exit(2);
}
// The Tauri CLI is a local npm package: run its JS entry with this Node, so
// no shell is needed (and arguments are passed through unchanged).
const [file, argv] =
  cmd === "tauri" ? [process.execPath, [join(root, "node_modules", "@tauri-apps", "cli", "tauri.js"), ...args]] : [cmd, args];
const child = spawn(file, argv, { stdio: "inherit", env });
child.on("error", (e) => {
  console.error(`cannot run ${cmd}: ${e.message}`);
  process.exit(1);
});
child.on("exit", (code, signal) => process.exit(signal ? 1 : (code ?? 1)));
