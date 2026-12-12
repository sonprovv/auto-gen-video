// Files around a Muse export, shared by muse.mjs and status.mjs. No browser.
//   muse_thread.txt  the chat this export is being made in
//   muse_log.json    messages already sent, by content, so none goes out twice
import { createHash } from "node:crypto";
import { existsSync, readFileSync, writeFileSync } from "node:fs";
import { basename, dirname, join, resolve } from "node:path";

/** Messages in an export file: the blocks between "---" lines. */
export function messagesIn(text) {
  const parts = text.replace(/\r\n/g, "\n").split(/\n---\n/);
  if (parts.length === 2) return [parts[1].trim()]; // muse_batch.md: everything below the line
  const msgs = [];
  for (let i = 1; i < parts.length; i += 2) msgs.push(parts[i].trim());
  return msgs.filter(Boolean);
}

const logFile = (file) => join(dirname(resolve(file)), "muse_log.json");
const hash = (text) => createHash("sha256").update(text).digest("hex").slice(0, 16);

function readLog(file) {
  const f = logFile(file);
  return existsSync(f) ? JSON.parse(readFileSync(f, "utf8")) : [];
}

/** The log entry for this exact text, if it was already sent. */
export function sentEntry(file, text) {
  return readLog(file).find((e) => e.hash === hash(text));
}

export function recordSent(file, step, text, thread) {
  const entry = { file: basename(file), step, hash: hash(text), thread: thread || null, at: new Date().toISOString() };
  writeFileSync(logFile(file), JSON.stringify([...readLog(file), entry], null, 2) + "\n");
}

/** Step numbers of `file` whose current text has been sent. */
export function sentSteps(file) {
  const log = readLog(file);
  return messagesIn(readFileSync(file, "utf8")).flatMap((m, i) => (log.some((e) => e.hash === hash(m)) ? [i + 1] : []));
}

/** The chat saved in `dir` or its parent (muse_videos/ sits inside export/). */
export function savedThread(dir) {
  for (const d of [resolve(dir), dirname(resolve(dir))]) {
    const f = join(d, "muse_thread.txt");
    if (existsSync(f)) return readFileSync(f, "utf8").trim();
  }
  return undefined;
}

export function saveThread(dir, url) {
  const f = join(resolve(dir), "muse_thread.txt");
  writeFileSync(f, url + "\n");
  return f;
}
