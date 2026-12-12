#!/usr/bin/env node
// Drive Muse (https://muse.ai/) in the user's own Chrome through the
// Playwright MCP Bridge extension. Needs PLAYWRIGHT_MCP_EXTENSION_TOKEN in
// the repo's .env (gitignored) and `@playwright/mcp` in node_modules.
//
//   node scripts/muse.mjs steps  <muse_batch.md|muse_characters.md>
//   node scripts/muse.mjs draft  <file.md> [--step N] [--attach f1,f2|dir] [--thread new|URL] [--send] [--again] [--shot out.png]
//   node scripts/muse.mjs sent   <file.md> --step N [--thread URL]      (the user pressed Send: log it)
//   node scripts/muse.mjs read   [export dir] [--thread URL] [--chars 4000] [--shot out.png]
//   node scripts/muse.mjs download <outdir> [--thread URL] [--wait 60]
//
// draft fills the Muse message box (and attaches files) in a new tab and
// leaves it open for the user to check and send. It only presses Send with
// --send, which the skill passes after the user has approved that message.
// A sent message is logged in muse_log.json next to the file and refused the
// second time unless --again. Without --thread, the chat saved in
// muse_thread.txt is used. Every run opens its own tab; read/download close it.

import { spawn } from "node:child_process";
import { readFileSync, readdirSync, statSync, writeFileSync, mkdirSync, existsSync, utimesSync } from "node:fs";
import { createHash } from "node:crypto";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { messagesIn, recordSent, savedThread, saveThread, sentEntry } from "./muse-files.mjs";

const repo = resolve(dirname(fileURLToPath(import.meta.url)), "..");
const MUSE = "https://muse.ai/";

function usage(msg) {
  if (msg) console.error(msg);
  console.error(readFileSync(fileURLToPath(import.meta.url), "utf8").split("\n").slice(4, 10).map((l) => l.replace(/^\/\/ ?/, "")).join("\n"));
  process.exit(2);
}

function parseArgs(argv) {
  const out = { _: [] };
  for (let i = 0; i < argv.length; i++) {
    const a = argv[i];
    if (a.startsWith("--")) {
      const key = a.slice(2);
      const next = argv[i + 1];
      if (next === undefined || next.startsWith("--")) out[key] = true;
      else out[key] = argv[++i];
    } else out._.push(a);
  }
  return out;
}

// ---------- minimal MCP stdio client ----------
function startServer() {
  const envFile = join(repo, ".env");
  const env = { ...process.env };
  if (existsSync(envFile)) {
    for (const line of readFileSync(envFile, "utf8").split(/\r?\n/)) {
      const m = line.match(/^([A-Z_][A-Z0-9_]*)=(.*)$/);
      if (m && !env[m[1]]) env[m[1]] = m[2].trim();
    }
  }
  if (!env.PLAYWRIGHT_MCP_EXTENSION_TOKEN) usage("PLAYWRIGHT_MCP_EXTENSION_TOKEN is not set (put it in .env)");
  const cli = join(repo, "node_modules/@playwright/mcp/cli.js");
  if (!existsSync(cli)) usage("run `npm install` first (needs @playwright/mcp)");
  const child = spawn(process.execPath, [cli, "--extension"], { env, cwd: repo, stdio: ["pipe", "pipe", "pipe"] });
  let buf = "";
  let nextId = 1;
  const pending = new Map();
  child.stderr.on("data", () => {});
  child.stdout.on("data", (d) => {
    buf += d;
    let i;
    while ((i = buf.indexOf("\n")) >= 0) {
      const line = buf.slice(0, i).trim();
      buf = buf.slice(i + 1);
      if (!line) continue;
      const msg = JSON.parse(line);
      const p = pending.get(msg.id);
      if (p) {
        pending.delete(msg.id);
        p(msg);
      }
    }
  });
  const rpc = (method, params) =>
    new Promise((res, rej) => {
      const id = nextId++;
      const t = setTimeout(() => rej(new Error(`timeout: ${method}`)), 900000);
      pending.set(id, (m) => {
        clearTimeout(t);
        m.error ? rej(new Error(JSON.stringify(m.error))) : res(m.result);
      });
      child.stdin.write(JSON.stringify({ jsonrpc: "2.0", id, method, params }) + "\n");
    });
  /** Call a tool; return the parsed "### Result" value, or throw its error. */
  const call = async (name, args) => {
    const r = await rpc("tools/call", { name, arguments: args });
    const text = (r.content || []).map((c) => c.text || "").join("\n");
    const img = (r.content || []).find((c) => c.type === "image");
    if (r.isError) throw new Error(text.split("\n").slice(0, 4).join(" "));
    const m = text.match(/### Result\s*\n(".*"|\d+|true|false|null)/);
    return { value: m ? JSON.parse(m[1]) : undefined, image: img?.data, text };
  };
  const code = (src) => call("browser_run_code_unsafe", { code: src }).then((r) => r.value);
  return {
    async init() {
      await rpc("initialize", { protocolVersion: "2025-06-18", capabilities: {}, clientInfo: { name: "rca-muse", version: "0.1" } });
      child.stdin.write(JSON.stringify({ jsonrpc: "2.0", method: "notifications/initialized" }) + "\n");
    },
    call,
    code,
    async shot(file) {
      const r = await call("browser_take_screenshot", {});
      if (r.image && file) {
        writeFileSync(file, Buffer.from(r.image, "base64"));
        console.log(`screenshot: ${file}`);
      }
    },
    close: () => child.kill(),
  };
}

const CLOSE_TAB = "async (page) => { await page.close(); return 1; }";

/** "new" → a fresh chat; a muse.ai URL → that chat; nothing → Muse's latest chat. */
function threadUrl(thread) {
  if (!thread || thread === true) return MUSE;
  if (thread === "new") return MUSE + "thread/new";
  if (!/^https:\/\/muse\.ai\//.test(thread)) usage(`--thread must be "new" or a https://muse.ai/ URL, not ${thread}`);
  return thread;
}

async function withMuse(fn, { keepOpen = false, thread } = {}) {
  const s = startServer();
  try {
    await s.init();
    const url = threadUrl(thread);
    await s.code(`async (page) => { await page.goto(${JSON.stringify(url)}); await page.getByRole('textbox', { name: 'Nhắn tin' }).waitFor({ timeout: 180000 }); await page.waitForTimeout(12000); return page.url(); }`);
    await fn(s);
  } finally {
    if (!keepOpen) await s.code(CLOSE_TAB).catch(() => {});
    s.close();
  }
}

// ---------- commands ----------
async function cmdSteps(file) {
  const msgs = messagesIn(readFileSync(file, "utf8"));
  msgs.forEach((m, i) => console.log(`${i + 1}. ${sentEntry(file, m) ? "[sent] " : ""}${m.split("\n")[0].slice(0, 110)} (${m.length} chars)`));
}

function pickMessage(file, opts) {
  const msgs = messagesIn(readFileSync(file, "utf8"));
  const step = Number(opts.step || 1);
  const text = msgs[step - 1];
  if (!text) usage(`${file} has ${msgs.length} message(s); --step ${step} does not exist`);
  return { msgs, step, text };
}

/** The user pressed Send in the tab: log it so it is not sent again. */
function cmdSent(file, opts) {
  if (!opts.step) usage("sent needs --step N");
  const { step, text } = pickMessage(file, opts);
  if (opts.thread && !/^https:\/\/muse\.ai\/.*thread\/(?!new)/.test(opts.thread)) usage("sent: --thread must be the chat's own https://muse.ai/thread/... URL");
  const url = opts.thread || savedThread(dirname(resolve(file)));
  if (opts.thread) saveThread(dirname(resolve(file)), url);
  if (!sentEntry(file, text)) recordSent(file, step, text, url);
  console.log(`step ${step} logged as sent${url ? ` in ${url}` : "; no chat URL known, pass --thread"}`);
}

async function cmdDraft(file, opts) {
  const { msgs, step, text } = pickMessage(file, opts);
  const before = sentEntry(file, text);
  if (before && !opts.again) throw new Error(`step ${step} was already sent at ${before.at}; pass --again only if the user wants it sent twice`);
  const attach = (opts.attach ? String(opts.attach).split(",") : []).map((f) => resolve(f.trim())).flatMap((f) => {
    if (!existsSync(f)) usage(`attachment not found: ${f}`);
    return statSync(f).isDirectory() ? readdirSync(f).map((n) => join(f, n)).filter((n) => statSync(n).isFile()) : [f];
  });
  await withMuse(
    async (s) => {
      if (attach.length) {
        await s.code(`async (page) => { await page.locator('input[type=file]').first().setInputFiles(${JSON.stringify(attach)}); await page.waitForTimeout(3000); return 1; }`);
        console.log(`attached ${attach.length} file(s)`);
      }
      await s.code(`async (page) => { const box = page.getByRole('textbox', { name: 'Nhắn tin' }); await box.fill(${JSON.stringify(text)}); return 1; }`);
      console.log(`filled message ${step}/${msgs.length} (${text.length} chars)`);
      if (opts.send) {
        // Wait for uploads, then press the send button (the one that
        // appears next to the box once it has text).
        const sent = await s.code(`async (page) => {
          const box = page.getByRole('textbox', { name: 'Nhắn tin' });
          for (let i = 0; i < 120; i++) {
            const busy = await page.locator('[role=status][aria-label*="tải" i], [role=progressbar]').filter({ visible: true }).count();
            if (!busy) break;
            await page.waitForTimeout(1000);
          }
          const btn = page.getByRole('button', { name: /^(Gửi|Send)/i }).filter({ visible: true }).last();
          if (await btn.count()) { await btn.click(); } else { await box.press('Enter'); }
          await page.waitForTimeout(4000);
          return (await box.inputValue()).length === 0;
        }`);
        if (!sent) {
          if (opts.shot) await s.shot(resolve(opts.shot));
          throw new Error("NOT SENT: the box still has text; take a look at the chat before trying again");
        }
        console.log("sent");
        // Log at once: a failure further down must not lead to a second send.
        recordSent(file, step, text, opts.thread && opts.thread !== "new" ? opts.thread : savedThread(dirname(resolve(file))));
        // A new chat gets its own URL once the first message is sent; keep
        // it next to the export so later steps go to the same chat.
        await s.code("async (page) => { await page.waitForTimeout(3000); return 1; }");
        const url = await s.code("async (page) => page.url()");
        if (url && /\/thread\/(?!new)/.test(url)) {
          const f = saveThread(dirname(resolve(file)), url);
          console.log(`thread: ${url} (saved to ${f})`);
        }
      } else {
        console.log("draft left in a new Muse tab: check it there and press Send, or rerun with --send once approved");
      }
      if (opts.shot) await s.shot(resolve(opts.shot));
    },
    { keepOpen: !opts.send, thread: opts.thread ?? savedThread(dirname(resolve(file))) },
  );
}

async function cmdRead(dir, opts) {
  const n = Number(opts.chars || 4000);
  await withMuse(async (s) => {
    const r = await s.code(`async (page) => {
      return await page.evaluate((n) => {
        const log = document.querySelector('[role=log]');
        const text = log ? log.innerText : '';
        const videos = Array.from(document.querySelectorAll('[role=log] video')).filter((v) => !(v.videoWidth === 480 && v.videoHeight === 480)).length;
        const busy = Array.from(document.querySelectorAll('[role=log] [role=status]')).map((e) => e.getAttribute('aria-label') || e.textContent).filter(Boolean);
        return JSON.stringify({ tail: text.slice(-n), videos_loaded: videos, loading: busy.slice(-5) });
      }, ${n});
    }`);
    const v = JSON.parse(r);
    console.log(v.tail);
    console.log(`\n[videos loaded in view: ${v.videos_loaded}; loading: ${JSON.stringify(v.loading)}]`);
    if (opts.shot) await s.shot(resolve(opts.shot));
  }, { thread: opts.thread ?? (dir && savedThread(dir)) });
}

async function cmdDownload(outdir, opts) {
  mkdirSync(outdir, { recursive: true });
  const wait = Number(opts.wait || 60) * 1000;
  await withMuse(async (s) => {
    // The chat list is column-reverse (scrollTop 0 = newest, negative = older)
    // and virtualised, so step upwards and pull each finished video when it
    // shows up. 480x480 clips are Muse's avatar.
    const seen = new Set();
    let idx = 0;
    const started = Date.now();
    let prev = null;
    let still = 0;
    await s.code(`async (page) => { await page.waitForTimeout(${wait}); return 1; }`);
    for (let k = 0; k < 200 && still < 4; k++) {
      const r = JSON.parse(
        await s.code(`async (page) => {
          const sc = await page.evaluateHandle(() => { let e = document.querySelector('[role=log]'); while (e && e.scrollHeight <= e.clientHeight + 5) e = e.parentElement; return e; });
          await sc.evaluate((e, y) => { e.scrollTop = y; }, ${-k * 400});
          await page.waitForTimeout(6000);
          const st = await sc.evaluate((e) => e.scrollTop);
          const vids = await page.evaluate(() => { let last = ''; const res = []; for (const el of document.querySelectorAll('strong, video')) { if (el.tagName === 'STRONG') { last = el.textContent.trim(); continue; } const src = el.currentSrc || el.src; if (src && src.startsWith('blob:') && el.videoWidth && !(el.videoWidth === 480 && el.videoHeight === 480)) res.push({ src, w: el.videoWidth, h: el.videoHeight, d: el.duration, group: last }); } return res; });
          return JSON.stringify({ st, vids });
        }`),
      );
      still = r.st === prev ? still + 1 : 0;
      prev = r.st;
      for (const v of r.vids) {
        if (seen.has(v.src)) continue;
        seen.add(v.src);
        const b64 = (await s.call("browser_evaluate", {
          function: `async () => { const u = new Uint8Array(await (await fetch(${JSON.stringify(v.src)})).arrayBuffer()); let s = ''; for (let i = 0; i < u.length; i += 0x8000) s += String.fromCharCode.apply(null, u.subarray(i, i + 0x8000)); return btoa(s); }`,
        })).value;
        const slug = (v.group || "video").normalize("NFD").replace(/[̀-ͯ]/g, "").replace(/đ/g, "d").replace(/Đ/g, "D").replace(/[^A-Za-z0-9]+/g, "_").replace(/^_|_$/g, "").slice(0, 40) || "video";
        const data = Buffer.from(b64, "base64");
        // Named by content, so a later run adds new versions and never
        // overwrites or duplicates one.
        const name = `${slug}_${v.w}x${v.h}_${createHash("sha256").update(data).digest("hex").slice(0, 6)}.mp4`;
        idx++;
        if (existsSync(join(outdir, name))) {
          console.log(`already have ${name}`);
          continue;
        }
        writeFileSync(join(outdir, name), data);
        // The chat is read newest first; keep that order in the file times,
        // because review-video.mjs takes the newest version of a creative.
        const when = new Date(started - idx * 1000);
        utimesSync(join(outdir, name), when, when);
        console.log(`saved ${name} (${Math.round((b64.length * 0.75) / 1024)} KB, ${Math.round(v.d * 10) / 10}s)`);
      }
    }
    console.log(`done: ${idx} video(s) in ${outdir}`);
    if (!idx) console.log("no video loaded; if your own Muse tab is open, close it and retry (Muse seems to stream media to one tab)");
  }, { thread: opts.thread ?? savedThread(outdir) });
}

const args = parseArgs(process.argv.slice(2));
const [cmd, target] = args._;
try {
  if (cmd === "steps" && target) await cmdSteps(target);
  else if (cmd === "draft" && target) await cmdDraft(target, args);
  else if (cmd === "sent" && target) cmdSent(target, args);
  else if (cmd === "read") await cmdRead(target, args);
  else if (cmd === "download" && target) await cmdDownload(target, args);
  else usage();
} catch (e) {
  console.error(`muse: ${e.message}`);
  process.exitCode = 1;
}
