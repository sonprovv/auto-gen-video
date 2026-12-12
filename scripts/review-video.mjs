#!/usr/bin/env node
// Review finished videos (Muse's MP4s) against the exported briefs.
//
//   node scripts/review-video.mjs <project> [--videos dir] [--map file.mp4=c1_9x16,...]
//   node scripts/review-video.mjs <project> --finish
//
// The first form matches each MP4 in <project>/export/muse_videos to a
// creative, measures what can be measured (size, length, sound, black or
// frozen parts) and writes, per creative, export/review/<id>/sheet_NN.jpg
// (three frames per storyboard scene) and review.json with one open verdict
// per scene and per acceptance criterion. Someone then looks at the sheets and
// fills the verdicts in: "pass", "fail" or "unsure", plus a note.
//
// --finish refuses open verdicts, then writes export/review/summary.md and
// export/muse_fixes.md: one correction message per failed video, in the format
// `muse.mjs steps|draft` reads. Nothing is sent anywhere.
import { spawnSync } from "node:child_process";
import { createHash } from "node:crypto";
import { copyFileSync, existsSync, mkdirSync, readdirSync, readFileSync, rmSync, statSync, writeFileSync } from "node:fs";
import { basename, dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const root = resolve(dirname(fileURLToPath(import.meta.url)), "..");
const VERDICTS = ["pass", "fail", "unsure"];
const SCENES_PER_SHEET = 4;

function fail(msg) {
  console.error(`review-video: ${msg}`);
  process.exit(2);
}

const argv = process.argv.slice(2);
const opts = { project: null, videos: null, map: {}, finish: false };
for (let i = 0; i < argv.length; i++) {
  const a = argv[i];
  const next = () => (i + 1 < argv.length ? argv[++i] : fail(`${a} needs a value`));
  if (a === "--videos") opts.videos = resolve(next());
  else if (a === "--finish") opts.finish = true;
  else if (a === "--map") {
    for (const pair of next().split(",")) {
      const cut = pair.lastIndexOf("=");
      if (cut < 1) fail(`--map wants file.mp4=creative_id, not "${pair}"`);
      opts.map[pair.slice(0, cut).trim()] = pair.slice(cut + 1).trim();
    }
  } else if (a.startsWith("--")) fail(`unknown option ${a}`);
  else if (!opts.project) opts.project = resolve(a);
  else fail(`unexpected argument ${a}`);
}
if (!opts.project) fail("usage: review-video.mjs <project> [--videos dir] [--map file.mp4=c1_9x16] | <project> --finish");

const exportDir = join(opts.project, "export");
const inputFile = join(exportDir, "muse_input.json");
if (!existsSync(inputFile)) fail(`${inputFile} not found; run \`rca export\` first`);
const creatives = JSON.parse(readFileSync(inputFile, "utf8")).creatives;
const byId = new Map(creatives.map((c) => [c.creative_id, c]));
const reviewDir = join(exportDir, "review");

// ---------- ffmpeg ----------
function findTool(name) {
  const exe = process.platform === "win32" ? `${name}.exe` : name;
  for (const d of [process.env.RCA_FFMPEG_DIR, join(root, "tools", "ffmpeg")].filter(Boolean)) {
    if (existsSync(join(d, exe))) return join(d, exe);
    if (existsSync(join(d, "bin", exe))) return join(d, "bin", exe);
  }
  return name;
}
function run(tool, args, cwd) {
  const r = spawnSync(findTool(tool), args, { cwd, encoding: "utf8", maxBuffer: 64 << 20 });
  if (r.error) fail(`could not start ${tool}: ${r.error.message}`);
  if (r.status !== 0) throw new Error(`${tool}: ${(r.stderr || "").trim().split("\n").slice(-3).join(" ")}`);
  return { out: r.stdout, err: r.stderr };
}

// ---------- matching ----------
const slug = (s) => s.normalize("NFD").replace(/[\u0300-\u036f]/g, "").replace(/đ/gi, "d").toLowerCase().replace(/[^a-z0-9]+/g, "_").replace(/^_|_$/g, "");

/** Which creative a file is: --map, its id in the file name, or title + shape. */
function matchCreative(file, w, h) {
  if (opts.map[file]) {
    if (!byId.has(opts.map[file])) fail(`--map: no creative "${opts.map[file]}" (have: ${[...byId.keys()].join(", ")})`);
    return opts.map[file];
  }
  const name = slug(file.replace(/\.[^.]+$/, ""));
  const ids = [...byId.keys()].filter((id) => new RegExp(`(^|_)${slug(id)}(_|$)`).test(name));
  if (ids.length === 1) return ids[0];
  if (ids.length > 1) return null;
  const shaped = creatives.filter((c) => {
    const [a, b] = c.aspect_ratio.split(":").map(Number);
    return Math.abs(w / h - a / b) < 0.03 && name.includes(slug(c.title).slice(0, 20));
  });
  return shaped.length === 1 ? shaped[0].creative_id : null;
}

// ---------- measuring ----------
function probe(file) {
  const j = JSON.parse(run("ffprobe", ["-v", "error", "-show_entries", "stream=codec_type,width,height:format=duration", "-of", "json", file]).out);
  const v = j.streams.find((s) => s.codec_type === "video");
  if (!v) throw new Error("no video stream");
  return { width: v.width, height: v.height, duration_sec: Number(j.format.duration) || 0, has_audio: j.streams.some((s) => s.codec_type === "audio") };
}

function measure(file, p, c) {
  const args = ["-hide_banner", "-nostats", "-i", file, "-vf", "blackdetect=d=0.3:pix_th=0.08,freezedetect=n=0.001:d=2.5"];
  if (p.has_audio) args.push("-af", "volumedetect");
  const log = run("ffmpeg", [...args, "-f", "null", "-"]).err;
  const num = (re) => [...log.matchAll(re)].map((m) => m.slice(1).map(Number));
  const volume = num(/mean_volume: (-?[\d.]+) dB/g)[0]?.[0] ?? null;
  const issues = [];
  const [a, b] = c.aspect_ratio.split(":").map(Number);
  if (Math.abs(p.width / p.height - a / b) > 0.03) issues.push(`The video is ${p.width}x${p.height}; it must be ${c.aspect_ratio}.`);
  if (Math.abs(p.duration_sec - c.duration_sec) > 1) issues.push(`The video is ${p.duration_sec.toFixed(1)} s long; it must be ${c.duration_sec} s.`);
  if (!p.has_audio || (volume !== null && volume < -60)) issues.push("The video has no audible sound; add the music described in the prompt.");
  for (const [s, e] of num(/black_start:([\d.]+) black_end:([\d.]+)/g)) issues.push(`The picture is black from ${s.toFixed(1)} to ${e.toFixed(1)} s.`);
  return {
    measured: { ...p, mean_volume_db: volume },
    issues,
    // A still end card or screenshot freezes on purpose, so only a hint.
    frozen_from_sec: num(/freeze_start: ([\d.]+)/g).map(([s]) => Number(s.toFixed(1))),
  };
}

// ---------- contact sheets ----------
function makeSheets(video, c, dur, dir) {
  const work = join(dir, "_work");
  rmSync(work, { recursive: true, force: true });
  mkdirSync(work, { recursive: true });
  const font = ["C:/Windows/Fonts/segoeuib.ttf", "C:/Windows/Fonts/arialbd.ttf", "/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf"].find(existsSync);
  if (!font) fail("no bold font found");
  copyFileSync(font, join(work, "font.ttf"));
  // Cells are big enough to read captions, faces and the status bar.
  const [a, b] = c.aspect_ratio.split(":").map(Number);
  const cw = a > b ? 640 : 400;
  const ch = Math.round((cw * b) / a / 2) * 2;
  const bar = 36;
  let n = 0;
  c.storyboard.forEach((s, i) => {
    for (const at of [0.15, 0.5, 0.85]) {
      const t = Math.min(s.start_sec + (s.end_sec - s.start_sec) * at, Math.max(0, dur - 0.1));
      writeFileSync(join(work, `l${n}.txt`), `#${i + 1} ${s.source || s.role}  ${t.toFixed(1)}s`);
      run("ffmpeg", ["-y", "-loglevel", "error", "-ss", t.toFixed(2), "-i", video, "-frames:v", "1", "-vf",
        `scale=${cw}:${ch}:force_original_aspect_ratio=decrease,pad=${cw}:${ch + bar}:(ow-iw)/2:${bar}:color=black,drawtext=fontfile=font.ttf:textfile=l${n}.txt:fontsize=22:fontcolor=white:x=8:y=6`,
        `f${String(n).padStart(3, "0")}.png`], work);
      n++;
    }
  });
  const sheets = [];
  const per = SCENES_PER_SHEET * 3;
  for (let k = 0; k * per < n; k++) {
    const count = Math.min(per, n - k * per);
    const name = `sheet_${String(k + 1).padStart(2, "0")}.jpg`;
    run("ffmpeg", ["-y", "-loglevel", "error", "-start_number", String(k * per), "-i", "f%03d.png", "-frames:v", "1", "-vf",
      `tile=${a > b ? 3 : 6}x${Math.ceil(count / (a > b ? 3 : 6))}:nb_frames=${count}:padding=6:color=0x444444`, "-q:v", "3", join("..", name)], work);
    sheets.push(name);
  }
  rmSync(work, { recursive: true, force: true });
  return sheets;
}

// ---------- commands ----------
function review() {
  const dir = opts.videos || join(exportDir, "muse_videos");
  const files = existsSync(dir) ? readdirSync(dir).filter((f) => /\.(mp4|mov|webm|m4v)$/i.test(f)) : [];
  if (!files.length) fail(`no videos in ${dir}`);
  for (const f of Object.keys(opts.map)) if (!files.includes(f)) fail(`--map: ${f} is not in ${dir}`);

  const picked = new Map();
  const unmatched = [];
  for (const file of files) {
    const path = join(dir, file);
    let p;
    try {
      p = probe(path);
    } catch (e) {
      unmatched.push(`${file}: unreadable (${e.message})`);
      continue;
    }
    const id = matchCreative(file, p.width, p.height);
    if (!id) {
      unmatched.push(`${file} (${p.width}x${p.height}, ${p.duration_sec.toFixed(1)}s)`);
      continue;
    }
    // Several files for one creative: the newest is the current version.
    const st = statSync(path);
    const old = picked.get(id);
    if (old) console.log(`  ${id}: ${old.mtime >= st.mtimeMs ? file : old.file} is an older version, skipped`);
    if (!old || st.mtimeMs > old.mtime) picked.set(id, { file, path, p, mtime: st.mtimeMs });
  }

  for (const [id, v] of [...picked].sort()) {
    const c = byId.get(id);
    const out = join(reviewDir, id);
    const jsonFile = join(out, "review.json");
    // Verdicts stay valid only for this exact video and brief.
    const sha = (x) => createHash("sha256").update(x).digest("hex").slice(0, 16);
    const videoSha = sha(readFileSync(v.path));
    const briefSha = sha(JSON.stringify([c.storyboard, c.acceptance_criteria, c.negative_prompt]));
    if (existsSync(jsonFile)) {
      const prev = JSON.parse(readFileSync(jsonFile, "utf8"));
      if (prev.video_sha === videoSha && prev.brief_sha === briefSha) {
        console.log(`  ${id}: already prepared, verdicts kept`);
        continue;
      }
    }
    rmSync(out, { recursive: true, force: true });
    mkdirSync(out, { recursive: true });
    const m = measure(v.path, v.p, c);
    const sheets = makeSheets(v.path, c, v.p.duration_sec, out);
    const open = { verdict: null, note: "" };
    writeFileSync(jsonFile, JSON.stringify({
      creative_id: id,
      video: v.path,
      video_sha: videoSha,
      brief_sha: briefSha,
      ...m,
      sheets,
      scenes: c.storyboard.map((s, i) => ({ scene: i + 1, time: `${s.start_sec}-${s.end_sec}`, source: s.source, expected: s.visual, caption: s.on_screen_text, characters: s.character_ids, ...open })),
      criteria: (c.acceptance_criteria || []).map((text) => ({ text, ...open })),
      must_not_show: { text: c.negative_prompt, ...open },
    }, null, 2));
    console.log(`  ${id}: ${v.file}, ${v.p.width}x${v.p.height}, ${v.p.duration_sec.toFixed(1)}s, ${sheets.length} sheet(s)${m.issues.length ? "\n    ! " + m.issues.join("\n    ! ") : ""}`);
  }
  const missing = creatives.filter((c) => !picked.has(c.creative_id)).map((c) => c.creative_id);
  console.log(`prepared ${picked.size} of ${creatives.length} creative(s) in ${reviewDir}`);
  if (missing.length) console.log(`no video yet: ${missing.join(", ")}`);
  if (unmatched.length) {
    console.log(`not matched, look at them and pass --map file.mp4=creative_id:\n  ${unmatched.join("\n  ")}`);
    process.exitCode = 1;
  }
}

function finish() {
  const ids = existsSync(reviewDir) ? readdirSync(reviewDir).filter((d) => existsSync(join(reviewDir, d, "review.json"))).sort() : [];
  if (!ids.length) fail("nothing reviewed yet; run without --finish first");
  const open = [];
  const rows = [];
  const fixes = [];
  for (const id of ids) {
    if (!byId.has(id)) {
      console.log(`  ${id}: no longer in the export, ignored`);
      continue;
    }
    const r = JSON.parse(readFileSync(join(reviewDir, id, "review.json"), "utf8"));
    const items = [
      ...r.scenes.map((s) => ({ ...s, where: `scene ${s.scene}`, what: `Scene ${s.scene} (${s.time.replace("-", "–")} s)`, want: s.expected + (s.caption ? ` On-screen text: "${s.caption}"` : "") })),
      ...r.criteria.map((k, i) => ({ ...k, where: `criterion ${i + 1}`, what: "Requirement", want: k.text })),
      { ...r.must_not_show, where: "must_not_show", what: "Not allowed", want: null },
    ];
    for (const it of items) {
      if (!VERDICTS.includes(it.verdict)) open.push(`${id}, ${it.where}: verdict is ${JSON.stringify(it.verdict)}`);
      else if (it.verdict !== "pass" && !String(it.note || "").trim()) open.push(`${id}, ${it.where}: "${it.verdict}" needs a note saying what is seen`);
    }
    const failed = items.filter((it) => it.verdict === "fail");
    const unsure = items.filter((it) => it.verdict === "unsure");
    const state = failed.length || r.issues.length ? "fix" : unsure.length ? "ask" : "ok";
    rows.push({ id, state, r, failed, unsure });
    if (state === "fix") {
      const lines = [
        ...r.issues.map((t) => `- ${t}`),
        ...failed.map((f) => `- ${f.what}: ${f.note.trim()}${f.want ? ` It should be: ${f.want}` : ""}`),
      ];
      fixes.push(`Please redo the video ${id} ("${byId.get(id).title}"). Keep everything that already works: the same characters, music, order and timing. Change only this:\n${lines.join("\n")}\nUse the same attached files as before, ${byId.get(id).aspect_ratio}, ${byId.get(id).duration_sec} seconds, and name the new version ${id}.`);
    }
  }
  if (open.length) fail(`${open.length} verdict(s) still open in export/review/<id>/review.json:\n  ${open.slice(0, 20).join("\n  ")}`);

  const label = { ok: "ĐẠT", fix: "CẦN SỬA", ask: "CẦN NGƯỜI XEM" };
  const missing = creatives.filter((c) => !rows.some((r) => r.id === c.creative_id)).map((c) => c.creative_id);
  const md = [`# Chấm video: ${basename(opts.project)}`, "", `${rows.filter((r) => r.state === "ok").length} đạt, ${rows.filter((r) => r.state === "fix").length} cần sửa, ${rows.filter((r) => r.state === "ask").length} cần người xem${missing.length ? `, ${missing.length} chưa có video (${missing.join(", ")})` : ""}.`, "", "Chấm bằng ảnh cắt từ video (3 ảnh mỗi cảnh), chưa nghe nhạc.", ""];
  for (const { id, state, r, failed, unsure } of rows) {
    md.push(`## ${id}: ${label[state]}`, "", `File: ${basename(r.video)}`, "");
    for (const t of r.issues) md.push(`- Đo được: ${t}`);
    for (const f of failed) md.push(`- Lỗi (${f.where}): ${f.note}`);
    for (const f of unsure) md.push(`- Chưa chắc (${f.where}): ${f.note}`);
    if (state !== "ok") md.push("");
  }
  writeFileSync(join(reviewDir, "summary.md"), md.join("\n"));
  const fixFile = join(exportDir, "muse_fixes.md");
  if (fixes.length) {
    writeFileSync(fixFile, `# Muse fixes: ${basename(opts.project)}, ${fixes.length}\n\nOne message per video, sent in the chat that made it.\n\n${fixes.map((f) => `---\n\n${f}\n\n---\n`).join("\n")}`);
  } else rmSync(fixFile, { force: true });
  for (const r of rows) console.log(`  ${r.id}: ${r.state}`);
  console.log(`summary: ${join(reviewDir, "summary.md")}${fixes.length ? `\nfix messages: ${fixFile} (${fixes.length})` : ""}`);
}

opts.finish ? finish() : review();
