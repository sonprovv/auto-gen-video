---
name: creative-analyzer
description: Run the whole Rust Creative Analyzer flow without ChatGPT. Download reference ads (TikTok profile or video links, or a local folder), preprocess them, analyse the contact sheets yourself, write the Creative DNA and story-driven Muse briefs (AI scenes, fictional characters, text and music) for a real app, check and fix them, export the Muse package, paste it into Muse in the user's Chrome with their approval, and review the videos Muse returns. Use when the user asks to analyse reference/competitor videos, make ad concepts or Muse briefs for an app, continue or check on such a project, or check finished Muse videos, e.g. "chạy creative analyzer", "phân tích video mẫu", "lấy mẫu từ tiktok ... làm brief", "làm tiếp dự án", "chấm video Muse".
---

# Creative Analyzer (end to end)

You play the role the plan gives to ChatGPT Web. The `rca` CLI does the mechanical parts: frames, contact sheets, prompts, validation and export. You do the judgement parts: analysis, DNA and briefs. Every answer goes into a file, and `rca check` must pass before you move on.

Run every command from the repo root (the folder with `Cargo.toml` and `crates/rca-cli`). Below, `<slug>` is a snake_case name taken from the app. Write the paths out in full in commands: `output/<slug>`, `output/<slug>_refs`. Projects under `output/` are gitignored; never commit them. Keep throwaway scripts in a new subfolder of the session scratchpad.

## Start here: new project or existing one?

```
node scripts/status.mjs                  # every project and its next step
node scripts/status.mjs output/<slug>    # one project, step by step
```

If the app already has a project, continue from its `next:` line instead of starting over, unless the user wants new concepts. The status comes from files only. It cannot know about messages the user sent to Muse by hand or videos they saved elsewhere, so ask when that matters.

### Several apps: keep each one separate

The user runs ads for many apps. Nothing from one app may leak into another.

- **One active project per app**, at `output/<slug>` with its own `profile.json` (`app_id`), refs, assets, cast, export and Muse chat. `status.mjs` shows the app of each project and warns when one app has several active projects or two apps share a character id. Move test runs and replaced projects to `output/_archive/` (move, never delete); folders starting with `_` are not listed.
- **Find the project by `app_id`**, not by folder name: before starting, read the `app_id` in each project's `profile.json`. Never take features, assets, characters or captions from another app's folder.
- **Its own cast.** Characters belong to one app. Give a new app new characters with new ids (check `status.mjs` for collisions), unless the user asks to reuse a cast; then copy the photo and form deliberately and note it.
- **`output/<slug>/NOTES.md`** holds that app's decisions and state: approved character photos (saved in `output/<slug>/characters/<id>.jpg`), what was delivered or sent, what the user asked for. Read it first when continuing; update it after every decision. Generator scripts for briefs go in `output/<slug>/work/`, not the scratchpad.
- **Memory is for lessons across apps only** (how to prompt Muse, the user's preferences). Never put one app's characters, concepts or progress in memory; they go in that app's `NOTES.md`.
- **Messages name the app.** In Telegram replies and file names, say which app a set of prompts is for.

Read these only when you reach them:

- `references/story-mode.md`: writing story briefs and characters (step 7)
- `references/muse.md`: drafting, sending and downloading in Muse (step 10)
- `references/review.md`: checking the finished videos (step 11)

## 0. Inputs (settle these first, then work without stopping)

Ask once only for what is missing and cannot be found.

- **App.** Name and package, or an existing `profile.json`.
- **Store listing.** The source of verified features and of the ad language. Look for it in the app's source repo (e.g. `output/store-listing-*.txt`) or fetch the Play Store page; otherwise ask.
- **References.** One of:
  - a TikTok profile or video URL(s), or any other URL yt-dlp supports;
  - a local folder of videos;
  - for Facebook Ad Library, run the `fb-ad-library-video-downloader` skill first, then treat its folder as local.
- **Assets** (optional). A folder of real logo, screenshots and screen recordings.
- **Defaults** unless the user says otherwise:
  - 5 references;
  - 13 concepts in story mode (3 for plain UI ads): about 9 everyday situations and 4 anime-fan stories, each different; see "Scenario variety" and "Anime and fandom stories" in `references/story-mode.md`;
  - 15 s;
  - ratios 9:16, 16:9 and 1:1;
  - **story mode**: `--ai-story --no-voiceover`. Each ad tells a short situation with AI-generated people and settings around the real app footage, with on-screen text and music only. This user asked for it; drop it only if they ask for plain UI ads.
- **Ad language.** It follows the target market (profile `countries`, store listing language), **not** the language the user chats in. A Vietnamese user ordering ads for a US listing gets `en`. Ask only when the market itself is unclear.

## 1. Tools

- **rca.** Use `target/release/rca.exe`. If it is missing, build it: `npm run cargo -- build --release -p rca-cli`.
- **ffmpeg.** `rca` finds it in `tools/ffmpeg` by itself. Call it directly as `tools/ffmpeg/ffmpeg.exe`.
- **yt-dlp.** `scripts/fetch-refs.mjs` looks in `RCA_YTDLP`, then `tools/yt-dlp/`, then PATH. If none has it, stop and tell the user. `scripts/setup-ytdlp.ps1` installs it project-local; the user runs it or approves it. Never install anything globally.

## 2. References

To list a profile and choose: `node scripts/fetch-refs.mjs <profile-url> --list --scan 30`.

Each line shows id, views, duration and title. Choose for **variety**, not only views:

- different hooks and styles;
- skip near-duplicates that only change the caption language;
- keep one weak performer if it shows a contrasting style.

Then download:

```
node scripts/fetch-refs.mjs <profile-url> --out output/<slug>_refs --ids id1,id2
```

`--count N` instead takes the N most viewed. A single video URL is downloaded as is. The folder gets a `refs.json` with URL, views and caption.

## 3. Preprocess

```
target/release/rca.exe preprocess output/<slug>_refs -o output/<slug> --mode app_ads
```

Each video gets `output/<slug>/references/<ref_id>/`. `ref_id` is a hash, not the TikTok id. The folder holds:

- `prompt.md`, which includes a "Nguồn video" section with URL and views when `refs.json` was present;
- `metadata.json` (`source_path`, `source_info`);
- `contact_*.jpg` and `frames/`.

Re-running keeps valid analyses. Add `--force` to rebuild the packages.

## 4. Analyse each reference (Template A)

For each `output/<slug>/references/<ref_id>/`:

1. Read `prompt.md` fully. It contains the schema, metadata, source and views, scene hints and frame list.
2. Read **every** `contact_*.jpg` with the Read tool. Labels `#NN mm:ss.cc` map to `frame_000NN`.
3. Write `analysis.txt` (or `analysis.json`) in that folder: one JSON object following the schema in `prompt.md`. Use the Write tool, never PowerShell `Set-Content`, which mangles UTF-8.
   - Describe only what is visible. Every scene needs `evidence` with real frame ids.
   - Scenes must cover 0 → duration without gaps.
   - Set `coverage.audio` to false, and add a limitation that the analysis is frames only.
   - Put the views in `summary` as context, e.g. "(87.4k organic views)".
   - Under `limitations`, name any licensed characters, watermarks or reposted creator footage, and any device or feature that does not match the app.

For more than ~8 references, hand batches to subagents with these rules and the folder paths. They write the files; you still run the check.

Check with `target/release/rca.exe check output/<slug>`.

- The check turns `*.txt` into `*.json` and keeps the original as `*.raw.txt`. Either name is fine to write.
- For any reference that is not OK, read `references/<id>/analysis_fix_prompt.md`, fix the JSON and run the check again.

## 5. Assets, then profile

Do assets first: the profile's `asset_ids` must match the manifest.

### Assets

1. Run `target/release/rca.exe assets output/<slug> <assets-dir>`.
2. Edit `output/<slug>/assets/manifest.json`, with the Edit tool or, for many assets, a small node script in the scratchpad:
   - Give every asset a factual `description`.
   - Correct `kind` where needed. Allowed kinds: `logo`, `screenshot`, `screen_recording`, `image`, `video`, `audio`, `other`.
   - Only `screenshot` and `screen_recording` count as real app footage for demo scenes.
   - A store screenshot with a marketing caption is still a `screenshot` if the real UI fills most of it. A feature graphic or mostly-art panel is an `image`.
3. Look at each image. For a video, make a tile sheet and read it:

```
tools/ffmpeg/ffmpeg.exe -i <file> -vf "fps=1/3,scale=270:-1,tile=4x3" -frames:v 1 <scratch>/sheet.png
```

### Profile (`output/<slug>/profile.json`)

Shape: `examples/app_profile.example.json`. Schema: `schemas/app_profile.schema.json`.

**verified_features**

- Take them from the store listing or the user. Never infer them from competitors.
- If the app's own real screenshots show something the listing does not mention, leave it out of `verified_features` and of the concepts, and mention it in the report so the user can confirm it.

**countries** and **target_language**: from what the user said, otherwise from the listing's store and language (an English Play listing with no other hint gives `["US"]` and `en`). Mention the assumption in the report.

**prohibited_claims** must always include:

- unverified features;
- battery saving or performance claims, unless they are verified;
- prices, "free" or trials while `pricing` is null.

### Real footage from the user's phone

This is allowed when adb is connected: `%LOCALAPPDATA%\Android\Sdk\platform-tools\adb.exe`.

- Use `exec-out screencap -p`, and `shell screenrecord` followed by `pull`.
- Navigating the user's own app is fine.
- **Never, without asking:**
  - press Apply, Turn on, Subscribe or Buy;
  - grant permissions;
  - change system settings.
- Delete recordings from the phone afterwards, and report what you left open.

## 6. Creative DNA (Template B)

```
target/release/rca.exe dna output/<slug> --profile output/<slug>/profile.json --concepts 13
```

Read `output/<slug>/dna_prompt.md` and write `output/<slug>/creative_dna.txt`.

- **Patterns.** Mark as `observed` only what the frames show. Explanations based on views are a `hypothesis`; name the confounds, such as posting date or organic reach. Record the views per reference in `notes`.
- **not_transferable.** Always check for:
  - franchise characters by name or recognisable lookalike, unless the profile's `licensed_ip` lists that franchise. Keep the appeal that made them work (anime style, fan culture, tropes) as transferable, rebuilt with original characters; see "Anime and fandom stories" in `references/story-mode.md`;
  - reposted creator clips or watermarks;
  - features or platforms the app does not have;
  - offers the profile does not back.
- **Concepts.** Build them only from verified features and transferable patterns. If the references share a body and only swap hooks, say so, and suggest a hook test.

Check and fix until the DNA is valid (`creative_dna_fix_prompt.md` on failure).

## 7. Briefs (Template C)

```
target/release/rca.exe briefs output/<slug> --profile output/<slug>/profile.json --ai-story --no-voiceover [--duration 15] [--ratios 9:16,16:9,1:1] [--language en] [--concepts c1,c2]
```

Ratios, duration and language are chosen **here**; export has no ratio option. Read `output/<slug>/briefs_prompt.md` and write `output/<slug>/briefs.txt`.

- **Storyboard.** It runs contiguously from 0 to the duration. At least one demo scene must use a real `screenshot` or `screen_recording` asset_id.
- **Missing shots.** A shot that needs footage you do not have:
  - gets `asset_id: null` and a `fallback_asset_id`, the closest real asset (also listed in `asset_ids`), so Muse can make a first version now. Muse handles stand-ins well.
  - is described exactly in `missing_assets`, with `status: "needs_assets"`.
  - Never invent an asset id. The export tells Muse which stand-ins to use, so `prompt_en` only describes the intended shot.
- **status.** `ready` only if every shot comes from attached assets or plain generated graphics.
- **Prompts** are ratio-neutral: no "vertical", "16:9" and so on. The export adds a format line for each ratio. On-screen text is exact, in the ad language.
- **The negative prompt** lists the not_transferable items and the prohibited claims. Phrase offers generically ("no prices, offers or trial wording") so the offer-word check does not fire on the ban itself.

In story mode (the default), read `references/story-mode.md` before writing: it covers scenarios, scene sources, characters and the no-voice rules.

Run the check. Treat **warnings as defects**: offer words, ratio words, missing layout notes, unused characters, long scenes. Fix and re-check until the briefs are clean (`briefs_fix_prompt.md` on failure).

## 8. Export

```
target/release/rca.exe export output/<slug> --copy-assets
```

The output has one folder per concept × ratio: `output/<slug>/export/creatives/<concept>_<ratio>/` (e.g. `c1_9x16`), holding `prompt.txt`, `storyboard.json` and `brief.md`. The whole set is also in `muse_input.json`, `prompts.csv` and `prompts.txt`.

Muse gets the export as follows:

- `export/muse_batch.md` is one message for all creatives, with the files in `export/assets` attached once.
- In story mode there is also `export/muse_characters.md`. It is sent first, in the same chat. Per character:
  - step A makes an original photo from the character's `form` (`templates/character_photo.json`);
  - step B turns that photo into the identity reference chart (`templates/character_sheet.json`, Vietnamese labels).
  - The videos then reuse the sheets.

`rca` itself never submits anything. This user does not want the desktop UI: never open `rca-desktop.exe`. You run every step yourself and hand over the prompts (step 12).

Re-exporting deletes `export/creatives`, drafts included. Rerun step 9 after it.

## 9. Draft videos (only when the user asks)

This user does not want draft MP4s made on Claude's own initiative: skip this step unless they ask for drafts, and delete any you made unasked. When asked, render a draft per `ready` creative, at least the 9:16 ones:

```
node scripts/render-draft.mjs output/<slug>/export/creatives/c2_9x16 [--video-start 7]
```

This writes `draft.mp4` in that folder. It cuts the real assets to the storyboard timing, adds slow zooms, captions in a top band, and a logo + button end card. It has no music. AI and graphic scenes become a storyboard card: the caption, who is in the scene and what happens.

- `--video-start` skips the part of a screen recording the brief says must not be shown.
- Check each draft: extract frames at a few timestamps with ffmpeg and read them. Look for captions covering UI and for anything listed in the negative prompt.
- Send the drafts with the report. Call them drafts; the final ads come from Muse.

## 10. Muse

Follow `references/muse.md`. Pressing Send always needs the user's approval for that message.

## 11. Review the finished videos

Follow `references/review.md`. Never pass a Muse video on as finished before this step.

## 12. Report

Write the report in the user's language (Vietnamese for this user). If the request came through Telegram, reply there. Include:

- references used: id, views, one line each;
- 3–5 DNA findings, including what must not be copied;
- each concept with its status, and for `needs_assets`, exactly what to film or capture;
- features seen in real screenshots that the listing does not confirm;
- the export path, with `muse_characters.md`, `muse_batch.md` and one file of the 9:16 prompts (one section per concept, with its scenario in a line of Vietnamese) attached, file names prefixed with the app slug (Telegram can send files). The user pastes these into Muse to generate the videos;
- while the user generates character photos and sends them back, review each one against its `form` (angle, proportions, face fields, marks, outfit, left/right) and fix as in "Getting characters right";
- after step 11: how many videos passed, what is being fixed, and what the user should check by eye or ear.

Quote the `rca check` and `rca export` summary lines. Never claim a step passed unless `rca check` said OK.

## Lessons from real runs

- Competitor ads often show iPhone lock screens or licensed characters. Neither carries over to an Android app with its own art.
- Contact sheet labels sit in a strip above each frame. Status-bar detail is visible, so check it.
- Before naming timestamps of a screen recording in briefs, make a 1 fps tile sheet of it and check every part for UI the profile bans. In Cutie Charge's recording the Buddy tab (0–6 s) shows banned toggles: the earlier batch used it by mistake. Restrict the prompt to safe seconds, take that feature from a screenshot, and render drafts with `--video-start` past the bad part.
- If yt-dlp is missing but the references were downloaded before, reuse those files (write a `refs.json` with what is known) instead of stopping; an analysis of the same video (same `ref_id`) in `output/_archive` can be reused after checking it against the frames.
- Do not send keystrokes to GUI windows, because they may land in the user's chat apps. Use the CLI, and `scripts/muse.mjs` for Muse; it targets its own tab.
