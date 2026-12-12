#!/usr/bin/env node
// Render a rough draft video (animatic) of one exported creative with
// FFmpeg, straight from its storyboard.json and the real assets. It is a
// preview of the brief, not the final ad: no music, simple motion.
//
//   node scripts/render-draft.mjs <project>/export/creatives/<id> [--out file.mp4]
//
// Needs `rca export --copy-assets` (assets in <project>/export/assets) and
// FFmpeg in tools/ffmpeg (or RCA_FFMPEG_DIR, or PATH).
import { spawnSync } from "node:child_process";
import { copyFileSync, existsSync, mkdirSync, readdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { basename, dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const root = resolve(dirname(fileURLToPath(import.meta.url)), "..");
const FPS = 30;

function fail(msg) {
  console.error(`render-draft: ${msg}`);
  process.exit(2);
}

const args = process.argv.slice(2);
const creativeDir = args[0] && !args[0].startsWith("--") ? resolve(args[0]) : fail("usage: render-draft.mjs <creative dir> [--out file.mp4]");
const outIdx = args.indexOf("--out");
const outFile = outIdx > 0 ? resolve(args[outIdx + 1]) : join(creativeDir, "draft.mp4");
// Where to start reading screen recordings (seconds), e.g. to skip a part
// the brief says must not be shown.
const vsIdx = args.indexOf("--video-start");
const videoStart = vsIdx > 0 ? Number(args[vsIdx + 1]) || 0 : 0;

const exportDir = resolve(creativeDir, "..", "..");
const projectDir = resolve(exportDir, "..");
const storyboard = JSON.parse(readFileSync(join(creativeDir, "storyboard.json"), "utf8"));
const scenes = Array.isArray(storyboard) ? storyboard : storyboard.storyboard || storyboard.scenes;
if (!Array.isArray(scenes) || scenes.length === 0) fail("storyboard.json has no scenes");

// Ratio from the folder name (c1_9x16) → canvas.
const ratio = (basename(creativeDir).match(/_(\d+)x(\d+)$/) || []).slice(1).map(Number);
const [W, H] = ratio[0] === 16 ? [1920, 1080] : ratio[0] === 1 ? [1080, 1080] : ratio[0] === 4 ? [1080, 1350] : [1080, 1920];
const portrait = H > W;

let colors = ["#8B5CF6", "#C4B5FD", "#F9A8D4", "#FFF1F7"];
try {
  const profile = JSON.parse(readFileSync(join(projectDir, "profile.json"), "utf8"));
  if (Array.isArray(profile.brand_colors) && profile.brand_colors.length >= 2) colors = profile.brand_colors;
} catch { /* defaults */ }
const accent = colors[0];
const soft = colors.slice(1, 3).length === 2 ? colors.slice(1, 3) : [colors[0], colors[1]];

function findTool(name) {
  const exe = process.platform === "win32" ? `${name}.exe` : name;
  for (const d of [process.env.RCA_FFMPEG_DIR, join(root, "tools", "ffmpeg")].filter(Boolean)) {
    if (existsSync(join(d, exe))) return join(d, exe);
    if (existsSync(join(d, "bin", exe))) return join(d, "bin", exe);
  }
  return name;
}
const ffmpeg = findTool("ffmpeg");
const ffprobe = findTool("ffprobe");

function run(cmd, argv, cwd) {
  const r = spawnSync(cmd, argv, { cwd, encoding: "utf8", maxBuffer: 64 << 20 });
  if (r.error) fail(`could not start ${cmd}: ${r.error.message}`);
  if (r.status !== 0) fail(`${basename(cmd)} failed:\n${(r.stderr || "").trim().split("\n").slice(-8).join("\n")}`);
  return r.stdout;
}

const assetsDir = join(exportDir, "assets");
const assetFiles = existsSync(assetsDir) ? readdirSync(assetsDir) : [];
function assetPath(id) {
  const f = assetFiles.find((n) => n.slice(0, n.lastIndexOf(".")) === id);
  return f ? join(assetsDir, f) : null;
}
const isVideo = (p) => /\.(mp4|mov|m4v|webm|mkv)$/i.test(p);
const durations = new Map();
function mediaDuration(p) {
  if (!durations.has(p)) {
    const out = run(ffprobe, ["-v", "error", "-show_entries", "format=duration", "-of", "default=nw=1:nk=1", p]);
    durations.set(p, Number(out.trim()) || 0);
  }
  return durations.get(p);
}

// drawtext cannot wrap or draw emoji: strip astral/emoji chars, wrap by width.
function captionLines(text, maxChars) {
  const clean = String(text || "").replace(/[\u{10000}-\u{10FFFF}\uFE0F\u200D]/gu, "").replace(/\s+/g, " ").trim();
  const lines = [];
  let line = "";
  for (const word of clean.split(" ")) {
    if (line && (line + " " + word).length > maxChars) {
      lines.push(line);
      line = word;
    } else line = line ? `${line} ${word}` : word;
  }
  if (line) lines.push(line);
  return lines.join("\n");
}

const work = join(creativeDir, "_draft_work");
rmSync(work, { recursive: true, force: true });
mkdirSync(work, { recursive: true });
const fontSrc = ["C:/Windows/Fonts/segoeuib.ttf", "C:/Windows/Fonts/arialbd.ttf", "/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf"].find(existsSync);
if (!fontSrc) fail("no bold font found");
copyFileSync(fontSrc, join(work, "font.ttf"));

const capSize = Math.round((portrait ? W : H) * 0.058);
const capWrap = portrait ? 22 : W === H ? 26 : 38;
// Captions get their own band at the top; footage sits below it, so the
// caption never covers the asset's own text or the status bar.
const band = Math.round(H * (portrait ? 0.2 : 0.18));
const capY = Math.round(band * 0.22);
const caption = (file) =>
  `drawtext=fontfile=font.ttf:textfile=${file}:fontsize=${capSize}:fontcolor=0x3B0764:text_align=center:line_spacing=${Math.round(capSize * 0.25)}` +
  `:box=1:boxcolor=white@0.9:boxborderw=${Math.round(capSize * 0.45)}:x=(w-text_w)/2:y=${capY}:alpha='min(1,t/0.25)'`;
const hex = (c) => c.replace("#", "0x");
const fill = (label) =>
  `split[${label}a][${label}b];[${label}a]scale=${W}:${H}:force_original_aspect_ratio=increase,crop=${W}:${H},boxblur=40:3,eq=brightness=0.06[${label}bg];` +
  `[${label}b]scale=${Math.round(W * 0.9)}:${H - band - Math.round(H * 0.03)}:force_original_aspect_ratio=decrease[${label}fg];` +
  `[${label}bg][${label}fg]overlay=(W-w)/2:${band}+(H-${band}-h)/2`;

const cursor = new Map(); // where each video asset was last used
const segments = [];
scenes.forEach((s, i) => {
  const dur = Math.max(0.5, Number(s.end_sec) - Number(s.start_sec));
  const frames = Math.round(dur * FPS);
  const seg = `seg_${String(i).padStart(2, "0")}.mp4`;
  const isCta = s.role === "cta";
  const text = isCta ? "" : captionLines(s.on_screen_text, capWrap);
  const capFile = `cap_${i}.txt`;
  writeFileSync(join(work, capFile), text);
  // A scene waiting on footage uses its stand-in, like the Muse prompt says.
  const assetId = s.asset_id || s.fallback_asset_id || null;
  const src = assetId ? assetPath(assetId) : null;
  if (assetId && !src) console.warn(`  scene ${i}: asset ${assetId} not in export/assets, drawing a placeholder`);
  const inputs = [];
  let graph;

  if (isCta) {
    const parts = String(s.on_screen_text || "").split(/\s*[|·•\n]\s*/).map((t) => t.trim()).filter(Boolean);
    const name = parts.length > 1 ? parts[0] : "";
    const button = parts.length ? parts[parts.length - 1] : "Download Now";
    writeFileSync(join(work, `name_${i}.txt`), name);
    writeFileSync(join(work, `btn_${i}.txt`), button);
    inputs.push("-f", "lavfi", "-i", `gradients=s=${W}x${H}:c0=${hex(soft[0])}:c1=${hex(soft[1])}:d=${dur}:r=${FPS}:speed=0.02`);
    const logo = src && !isVideo(src) ? src : null;
    if (logo) inputs.push("-loop", "1", "-framerate", String(FPS), "-t", String(dur), "-i", logo);
    const L = Math.round(Math.min(W, H) * 0.34);
    const big = Math.round(capSize * 1.15);
    const btnSize = Math.round(big * 0.8);
    // Wide enough for the label (bold glyphs average ~0.62 em).
    const bw = Math.min(Math.round(W * 0.9), Math.max(Math.round(Math.min(W, H) * 0.56), Math.round(button.length * btnSize * 0.62 + btnSize * 2))), bh = Math.round(big * 2.1);
    const by = Math.round(H * (portrait ? 0.62 : 0.68));
    graph =
      (logo ? `[1:v]scale=${L}:${L}:force_original_aspect_ratio=decrease,format=rgba,fade=t=in:st=0:d=0.3:alpha=1[logo];[0:v][logo]overlay=(W-w)/2:${Math.round(H * (portrait ? 0.28 : 0.16))}[b0];[b0]` : `[0:v]`) +
      `drawtext=fontfile=font.ttf:textfile=name_${i}.txt:fontsize=${big}:fontcolor=0x3B0764:x=(w-text_w)/2:y=${by - Math.round(big * 2.2)}:alpha='min(1,max(0,(t-0.3)/0.3))',` +
      `drawbox=x=${(W - bw) / 2}:y=${by}:w=${bw}:h=${bh}:color=${hex(accent)}@1:t=fill:enable='gte(t,0.6)',` +
      `drawtext=fontfile=font.ttf:textfile=btn_${i}.txt:fontsize=${btnSize}:fontcolor=white:x=(w-text_w)/2:y=${by}+(${bh}-text_h)/2:enable='gte(t,0.6)'`;
  } else if (src && isVideo(src)) {
    const total = mediaDuration(src);
    const speed = 2;
    const need = dur * speed;
    let start = cursor.has(src) ? cursor.get(src) : Math.min(videoStart, total);
    if (start + need > total) start = Math.max(0, total - need);
    cursor.set(src, start + need >= total ? Math.min(videoStart, total) : start + need);
    inputs.push("-ss", start.toFixed(2), "-t", need.toFixed(2), "-i", src);
    graph = `[0:v]setpts=(PTS-STARTPTS)/${speed},fps=${FPS},${fill("v")},trim=duration=${dur},setpts=PTS-STARTPTS`;
  } else if (src) {
    // Still image: compose once, then a slow Ken Burns push (towards the top
    // when the shot is about the status bar).
    inputs.push("-i", src);
    const top = /status bar|top|zoom/i.test(`${s.camera} ${s.visual}`);
    const y = top ? "ih*0.02" : "ih/2-(ih/zoom/2)";
    graph = `[0:v]${fill("i")},scale=${W * 2}:${H * 2},zoompan=z='min(1+0.12*on/${frames},1.12)':x='iw/2-(iw/zoom/2)':y='${y}':d=${frames}:s=${W}x${H}:fps=${FPS}`;
  } else {
    // No footage (AI shot or graphic): a storyboard card that says what the
    // finished video will show here, so the story can be judged from the draft.
    const label = s.source === "ai" ? "AI SCENE" : "GRAPHIC";
    const who = (s.character_ids || []).join(", ");
    const size = Math.round(capSize * 0.62);
    writeFileSync(join(work, `tag_${i}.txt`), who ? `${label}  |  ${who}` : label);
    writeFileSync(join(work, `card_${i}.txt`), captionLines(s.visual, portrait ? 36 : W === H ? 36 : 62));
    inputs.push("-f", "lavfi", "-i", `gradients=s=${W}x${H}:c0=0xF4F4F5:c1=${hex(soft[1])}:d=${dur}:r=${FPS}:speed=0.015`);
    graph =
      `[0:v]drawtext=fontfile=font.ttf:textfile=tag_${i}.txt:fontsize=${size}:fontcolor=${hex(accent)}:x=(w-text_w)/2:y=${band + Math.round(H * 0.08)},` +
      `drawtext=fontfile=font.ttf:textfile=card_${i}.txt:fontsize=${size}:fontcolor=0x3F3F46:text_align=center:line_spacing=${Math.round(size * 0.4)}:x=(w-text_w)/2:y=${band + Math.round(H * 0.08) + size * 2}`;
  }

  graph += (text ? `,${caption(capFile)}` : "") + `,fade=t=in:st=0:d=0.15,format=yuv420p[out]`;
  run(ffmpeg, ["-y", "-hide_banner", "-loglevel", "error", ...inputs, "-filter_complex", graph, "-map", "[out]", "-t", String(dur), "-r", String(FPS), "-c:v", "libx264", "-preset", "veryfast", "-crf", "20", "-an", seg], work);
  segments.push(seg);
  console.log(`  ${String(s.start_sec).padStart(4)}–${s.end_sec}s ${s.role.padEnd(9)} ${assetId ? assetId + (s.asset_id ? "" : " (stand-in)") : s.source === "ai" ? "(AI scene card)" : "(graphic card)"}`);
});

writeFileSync(join(work, "list.txt"), segments.map((s) => `file '${s}'`).join("\n"));
const total = scenes.reduce((a, s) => a + Math.max(0.5, s.end_sec - s.start_sec), 0);
run(ffmpeg, ["-y", "-hide_banner", "-loglevel", "error", "-f", "concat", "-safe", "0", "-i", "list.txt", "-f", "lavfi", "-t", String(total), "-i", "anullsrc=r=44100:cl=stereo",
  "-c:v", "copy", "-c:a", "aac", "-shortest", "-movflags", "+faststart", outFile], work);
rmSync(work, { recursive: true, force: true });
console.log(`draft: ${outFile} (${W}x${H}, ${total}s, no music)`);
