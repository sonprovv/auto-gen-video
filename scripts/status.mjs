#!/usr/bin/env node
// Where each project stands and what to do next, read from its files only.
//
//   node scripts/status.mjs                 all projects under output/
//   node scripts/status.mjs output/<slug>   one project, step by step
import { existsSync, readdirSync, readFileSync, statSync } from "node:fs";
import { basename, dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { messagesIn, sentSteps } from "./muse-files.mjs";

const root = resolve(dirname(fileURLToPath(import.meta.url)), "..");
const json = (f) => {
  try {
    return JSON.parse(readFileSync(f, "utf8"));
  } catch {
    return null;
  }
};
const mtime = (f) => (existsSync(f) ? statSync(f).mtimeMs : 0);
const list = (d) => (existsSync(d) ? readdirSync(d) : []);
const usable = (s) => s === "valid" || s === "valid_with_warnings" || s === "warnings";

/** Steps in order; the first that is not done is the next thing to do. */
function steps(p) {
  const f = (...x) => join(p, ...x);
  const out = [];
  const add = (name, done, info, next) => out.push({ name, done, info, next });

  const refs = list(f("references")).filter((d) => existsSync(f("references", d, "prompt.md")));
  add("references", refs.length > 0, `${refs.length} preprocessed`, "step 2-3: download references, then rca preprocess");
  const bad = refs.filter((d) => !usable(json(f("references", d, "analysis_check.json"))?.status));
  add("analyses", refs.length > 0 && !bad.length, `${refs.length - bad.length}/${refs.length} valid${bad.length ? `; open: ${bad.join(", ")}` : ""}`, "step 4: write the open analyses, then rca check");
  const assets = json(f("assets", "manifest.json"));
  const assetList = Array.isArray(assets) ? assets : assets?.assets || [];
  add("assets", assetList.length > 0, `${assetList.length} in the manifest`, "step 5: rca assets, then describe each asset");
  add("profile", !!json(f("profile.json")), "", "step 5: write profile.json");

  const dna = f("creative_dna.json");
  const dnaOk = usable(json(f("creative_dna_check.json"))?.status) && existsSync(dna);
  add("creative DNA", dnaOk, "", "step 6: rca dna, write creative_dna.txt, rca check");
  const briefs = f("briefs.json");
  const briefsCheck = json(f("briefs_check.json"));
  const briefsOk = usable(briefsCheck?.status) && existsSync(briefs);
  const warnings = briefsCheck?.warnings?.length || 0;
  add("briefs", briefsOk && !warnings, warnings ? `${warnings} warning(s)` : "", "step 7: rca briefs, write briefs.txt, rca check until no warnings");

  const input = json(f("export", "muse_input.json"));
  const creatives = input?.creatives || [];
  // rca check rewrites nothing when briefs are unchanged, so a newer
  // briefs.json means the export no longer matches it.
  const stale = input && mtime(briefs) > mtime(f("export", "muse_input.json"));
  const ready = creatives.filter((c) => c.status === "ready").length;
  add("export", !!input && !stale, input ? `${creatives.length} creatives, ${ready} ready${stale ? "; OLDER than briefs.json" : ""}` : "", "step 8: rca export --copy-assets");

  const exp = f("export");
  for (const [name, file] of [["Muse characters", "muse_characters.md"], ["Muse batch", "muse_batch.md"]]) {
    if (!existsSync(join(exp, file))) continue;
    const total = messagesIn(readFileSync(join(exp, file), "utf8")).length;
    const sent = sentSteps(join(exp, file));
    const open = Array.from({ length: total }, (_, i) => i + 1).find((n) => !sent.includes(n));
    add(name, !open, `${sent.length}/${total} logged as sent`, `references/muse.md: draft ${file} step ${open}, ask the user, then send`);
  }
  const videos = list(join(exp, "muse_videos")).filter((x) => /\.(mp4|mov|webm|m4v)$/i.test(x)).length;
  add("Muse videos", videos > 0 && videos >= creatives.length, `${videos} file(s) for ${creatives.length} creatives`, "references/muse.md: read the chat, download the finished videos");
  const summary = join(exp, "review", "summary.md");
  const newest = Math.max(0, ...list(join(exp, "muse_videos")).map((x) => mtime(join(exp, "muse_videos", x))));
  const reviewed = existsSync(summary) && mtime(summary) >= newest;
  const fixFile = join(exp, "muse_fixes.md");
  const fixes = reviewed && existsSync(fixFile) ? messagesIn(readFileSync(fixFile, "utf8")).length : 0;
  const fixesSent = fixes ? sentSteps(fixFile).length : 0;
  add("review", reviewed && !fixes, fixes ? `${fixes} video(s) to fix, ${fixesSent} request(s) logged as sent` : "",
    !fixes ? "references/review.md: review-video.mjs, fill the verdicts, --finish"
      : fixesSent < fixes ? "references/muse.md: draft muse_fixes.md, ask the user, then send"
        : "references/muse.md: download the new versions, then review again");
  return out;
}

const arg = process.argv[2];
if (arg) {
  const p = resolve(arg);
  if (!existsSync(p)) {
    console.error(`status: ${p} not found`);
    process.exit(2);
  }
  const s = steps(p);
  for (const x of s) console.log(`${x.done ? "[x]" : "[ ]"} ${x.name}${x.info ? `: ${x.info}` : ""}`);
  const next = s.find((x) => !x.done);
  console.log(next ? `next: ${next.next}` : "next: nothing, all steps are done");
} else {
  const out = join(root, "output");
  const projects = list(out).filter((d) => existsSync(join(out, d, "references")));
  if (!projects.length) console.log("no projects under output/");
  for (const d of projects.sort((a, b) => mtime(join(out, b)) - mtime(join(out, a)))) {
    const s = steps(join(out, d));
    const next = s.find((x) => !x.done);
    console.log(`${basename(d)}: ${s.filter((x) => x.done).length}/${s.length} done; next: ${next ? next.next : "nothing"}`);
  }
}
