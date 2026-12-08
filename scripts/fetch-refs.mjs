#!/usr/bin/env node
// Download reference videos with yt-dlp (TikTok profiles or single video
// URLs, or anything else yt-dlp supports) and record what was fetched.
//
//   node scripts/fetch-refs.mjs <url> --list [--scan 30]
//   node scripts/fetch-refs.mjs <url> --out <dir> [--count 5] [--scan 30]
//   node scripts/fetch-refs.mjs <url> --out <dir> --ids 7672790696918568212,7672865064092830977
//
// A profile URL is listed (newest --scan posts) and either printed (--list),
// narrowed to --ids, or the --count most viewed are taken. A video URL is
// downloaded as is. <dir>/refs.json keeps id, url, views, title and file so
// the analysis can mention how each reference performed.
//
// yt-dlp is looked up in RCA_YTDLP, then tools/yt-dlp/yt-dlp(.exe), then
// PATH. Run scripts/setup-ytdlp.ps1 to put a copy in tools/ (no global
// install).
import { spawnSync } from "node:child_process";
import { existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const root = resolve(dirname(fileURLToPath(import.meta.url)), "..");

function parseArgs(argv) {
  const opts = { url: null, out: null, count: 5, scan: 30, ids: null, list: false };
  for (let i = 0; i < argv.length; i++) {
    const a = argv[i];
    const next = () => {
      if (i + 1 >= argv.length) fail(`${a} needs a value`);
      return argv[++i];
    };
    if (a === "--out") opts.out = next();
    else if (a === "--count") opts.count = Number(next());
    else if (a === "--scan") opts.scan = Number(next());
    else if (a === "--ids") opts.ids = next().split(",").map((s) => s.trim()).filter(Boolean);
    else if (a === "--list") opts.list = true;
    else if (a.startsWith("--")) fail(`unknown option ${a}`);
    else if (!opts.url) opts.url = a;
    else fail(`unexpected argument ${a}`);
  }
  if (!opts.url) fail("usage: fetch-refs.mjs <url> (--list | --out <dir>) [--count N] [--scan N] [--ids a,b]");
  if (!opts.list && !opts.out) fail("--out <dir> is required unless --list is given");
  if (!(opts.count > 0) || !(opts.scan > 0)) fail("--count and --scan must be positive numbers");
  return opts;
}

function fail(msg) {
  console.error(`fetch-refs: ${msg}`);
  process.exit(2);
}

function findYtDlp() {
  const exe = process.platform === "win32" ? "yt-dlp.exe" : "yt-dlp";
  const candidates = [process.env.RCA_YTDLP, join(root, "tools", "yt-dlp", exe)].filter(Boolean);
  for (const c of candidates) if (existsSync(c)) return c;
  const probe = spawnSync("yt-dlp", ["--version"], { encoding: "utf8" });
  if (probe.status === 0) return "yt-dlp";
  fail("yt-dlp not found: run scripts/setup-ytdlp.ps1, or set RCA_YTDLP to an existing yt-dlp");
}

function run(ytdlp, args) {
  const r = spawnSync(ytdlp, ["--no-warnings", ...args], { encoding: "utf8", maxBuffer: 64 << 20 });
  if (r.error) fail(`could not start yt-dlp: ${r.error.message}`);
  if (r.status !== 0) fail(`yt-dlp failed (${r.status}): ${(r.stderr || "").trim().split("\n").slice(-3).join(" | ")}`);
  return r.stdout;
}

// A post page rather than a profile/playlist.
const isSingleVideo = (url) => /\/video\/\d+|\/photo\/\d+|[?&]v=|youtu\.be\/|\/reel\/|\/watch\//.test(url);

function listProfile(ytdlp, url, scan) {
  const out = run(ytdlp, ["--flat-playlist", "--playlist-end", String(scan), "-J", url]);
  const data = JSON.parse(out);
  return (data.entries || []).map((e) => ({
    id: String(e.id),
    url: e.url || e.webpage_url || `${url.replace(/\/$/, "")}/video/${e.id}`,
    views: e.view_count ?? null,
    likes: e.like_count ?? null,
    duration_sec: e.duration ?? null,
    title: (e.title || e.description || "").replace(/\s+/g, " ").trim(),
    uploader: data.uploader || data.title || null,
  }));
}

function download(ytdlp, entry, out) {
  const template = join(out, "%(id)s.%(ext)s");
  const printed = run(ytdlp, ["-f", "b[ext=mp4]/b", "-o", template, "--print", "after_move:filepath", "--no-simulate", entry.url]);
  const file = printed.trim().split(/\r?\n/).pop();
  if (!file || !existsSync(file)) fail(`download of ${entry.url} produced no file`);
  return file;
}

const opts = parseArgs(process.argv.slice(2));
const ytdlp = findYtDlp();

let picked;
if (isSingleVideo(opts.url)) {
  const meta = JSON.parse(run(ytdlp, ["-J", opts.url]));
  picked = [{
    id: String(meta.id), url: meta.webpage_url || opts.url, views: meta.view_count ?? null, likes: meta.like_count ?? null,
    duration_sec: meta.duration ?? null, title: (meta.title || meta.description || "").replace(/\s+/g, " ").trim(),
    uploader: meta.uploader ?? null,
  }];
} else {
  const entries = listProfile(ytdlp, opts.url, opts.scan);
  if (opts.list) {
    for (const e of entries) console.log(JSON.stringify(e));
    process.exit(0);
  }
  if (opts.ids) {
    picked = opts.ids.map((id) => entries.find((e) => e.id === id) || fail(`id ${id} is not among the newest ${opts.scan} posts; raise --scan`));
  } else {
    picked = [...entries].sort((a, b) => (b.views ?? -1) - (a.views ?? -1)).slice(0, opts.count);
  }
}
if (opts.list) {
  for (const e of picked) console.log(JSON.stringify(e));
  process.exit(0);
}

const out = resolve(opts.out);
mkdirSync(out, { recursive: true });
const indexPath = join(out, "refs.json");
const index = existsSync(indexPath) ? JSON.parse(readFileSync(indexPath, "utf8")) : { refs: [] };
for (const e of picked) {
  const file = download(ytdlp, e, out);
  const rec = { ...e, file, source: opts.url, fetched_at: new Date().toISOString() };
  index.refs = index.refs.filter((r) => r.id !== e.id).concat(rec);
  console.log(`OK  ${e.id}  views=${e.views ?? "?"}  ${e.title.slice(0, 60)}`);
}
writeFileSync(indexPath, JSON.stringify(index, null, 2));
console.log(`${picked.length} video(s) in ${out}; index: ${indexPath}`);
