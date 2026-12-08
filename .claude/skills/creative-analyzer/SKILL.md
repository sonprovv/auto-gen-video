---
name: creative-analyzer
description: Run the whole Rust Creative Analyzer flow without ChatGPT. Download reference ads (TikTok profile or video links, or a local folder), preprocess them, analyse the contact sheets yourself, write the Creative DNA and story-driven Muse briefs (AI scenes, fictional characters, text and music) for a real app, check and fix them, export the Muse package, and paste it into Muse in the user's Chrome with their approval. Use when the user asks to analyse reference/competitor videos, make ad concepts or Muse briefs for an app, or "chạy creative analyzer", "phân tích video mẫu", "lấy mẫu từ tiktok ... làm brief".
---

# Creative Analyzer (end to end)

You play the role the plan gives to ChatGPT Web. The `rca` CLI does the mechanical parts: frames, contact sheets, prompts, validation and export. You do the judgement parts: analysis, DNA and briefs. Every answer goes into a file, and `rca check` must pass before you move on.

Run every command from the repo root (the folder with `Cargo.toml` and `crates/rca-cli`). Below, `<slug>` is a snake_case name taken from the app. Write the paths out in full in commands: `output/<slug>`, `output/<slug>_refs`. Projects under `output/` are gitignored; never commit them. Keep throwaway scripts in a new subfolder of the session scratchpad.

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
  - 3 concepts;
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
target/release/rca.exe dna output/<slug> --profile output/<slug>/profile.json --concepts 3
```

Read `output/<slug>/dna_prompt.md` and write `output/<slug>/creative_dna.txt`.

- **Patterns.** Mark as `observed` only what the frames show. Explanations based on views are a `hypothesis`; name the confounds, such as posting date or organic reach. Record the views per reference in `notes`.
- **not_transferable.** Always check for:
  - licensed IP;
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

### Story mode (`--ai-story --no-voiceover`)

The prompt adds rules 9–10; the check enforces them.

- **Scenario per brief.** `setting` gives place, time, light and mood. `situation` is an everyday moment the profile's audience knows: a feeling or small problem, then discovering the app, then the payoff and a reaction. Use a different situation per concept, and make it readable without words.
- **Scene sources.** Every scene gets `"source"`:
  - `ai`: people and settings Muse generates;
  - `app`: real assets;
  - `graphic`: text cards and the end card.
- **Minimums.** At least 2 `ai` scenes, and at least one `app` demo with a real screenshot or recording. At least 5 scenes for 15 s, none longer than 4 s.
- **AI scenes never draw the app UI.** Show the phone from the back, blur its screen, cut to an `app` scene, or composite the real screenshot onto the screen (then set `asset_id`).
- **Characters.** Design them for the situation, the way the user's reference KOC prompt does. Declare them once in top-level `characters`, then put their ids in each scene's `character_ids`. Use at most 3 per batch.
  - `character_id`: a short ASCII name, e.g. `mai`.
  - `role`: what they are in the story.
  - `description`: a fictional adult (18+). Give gender, age, build, face shape, hair style and colour, eye colour, skin, and personality, in enough detail to generate an original photo.
  - `wardrobe`: trendy Gen-Z fashion that suits the app's audience. Crop tops, off-shoulder tops, shorts or bike shorts and sneakers are fine. Never underwear, swimwear or suggestive poses.
  - Never base a character on a real or famous person.
- **Prompt text.** `prompt_en` names characters by id. The export adds the line that keeps each one identical to their character sheet, and the no-voice line.
- **No voice.** Set every `voiceover` and the brief's `voice` to null. Keep on-screen text short enough to read during its scene. `music` describes the beat per section.

Run the check. Treat **warnings as defects**: offer words, ratio words, missing layout notes, unused characters, long scenes. Fix and re-check until the briefs are clean (`briefs_fix_prompt.md` on failure).

## 8. Export

```
target/release/rca.exe export output/<slug> --copy-assets
```

The output has one folder per concept × ratio: `output/<slug>/export/creatives/<concept>_<ratio>/` (e.g. `c1_9x16`), holding `prompt.txt`, `storyboard.json` and `brief.md`. The whole set is also in `muse_input.json`, `prompts.csv` and `prompts.txt`.

Muse gets the export as follows:

- `export/muse_batch.md` is one message for all creatives, with the files in `export/assets` attached once.
- In story mode there is also `export/muse_characters.md`. It is sent first, in the same chat. Per character:
  - step A makes an original photo;
  - step B turns that photo into the identity reference chart (`templates/character_sheet.json`, Vietnamese labels).
  - The videos then reuse the sheets.

`rca` itself never submits anything. Optionally show the result: `target/release/rca-desktop.exe <absolute project path>`.

## 8a. Sending to Muse from the user's Chrome

Muse (muse.ai) is Meta's personal agent. It has no public API, and its terms require a person to review actions, so **pressing Send always needs the user's approval for that message**.

The user wants you to paste into Muse yourself. `scripts/muse.mjs` drives their Chrome through the Playwright MCP Bridge extension, using the token in the gitignored `.env`.

- **List the messages.**
  ```
  node scripts/muse.mjs steps output/<slug>/export/muse_characters.md
  ```
  Use `muse_batch.md` for the video batch (one message).
- **Draft.**
  ```
  node scripts/muse.mjs draft <file> --step N [--attach f1,f2] --shot <scratch>/draft.png
  ```
  This opens a new Muse tab, attaches the files, fills the box, and leaves the tab open without sending. For the batch, attach every file in `export/assets`.
- **Chat.** Each project gets its own Muse chat.
  - The first message goes to a new chat: add `--thread new` (https://muse.ai/thread/new).
  - After that send, the chat URL is saved in `export/muse_thread.txt`. Later `draft` runs on files in that folder reuse it by themselves.
  - For `read` and `download`, pass `--thread <that URL>`.
- **Ask on Telegram.** Name the exact message, e.g. "Gửi bước 1/4 (ảnh gốc nhân vật mai) vào Muse?". Approval covers only what you named. "gửi hết" covers the steps you listed in that question.
- **Send once approved.** Rerun the same draft command with `--send`, or the user presses Send in the tab.
- **Wait for Muse.**
  ```
  node scripts/muse.mjs read --thread <url> --chars 3000 --shot <scratch>/muse.png
  ```
  Look at the screenshot. Character steps go strictly in order: check each photo and sheet before drafting the next step. Redo a photo that looks like a real or famous person, or that drifts from the description.
- **Get the videos.**
  ```
  node scripts/muse.mjs download output/<slug>/export/muse_videos --thread <url>
  ```
  Muse often streams media only to the user's own tab: a second tab shows "Không tìm thấy video" (video not found) and the download finds nothing. Then ask the user either to close their Muse tab and retry, or to save the MP4s into that folder themselves.
- **Review** each MP4 against its `acceptance_criteria`: extract frames with ffmpeg at the scene boundaries and read them.

**Tabs.** Every run opens a tab. `read` and `download` close theirs; `draft` leaves its tab open for review. Do not loop runs. The user dislikes a pile of tabs.

## 8b. Draft videos (users expect to see a video)

Render a draft for each `ready` creative, at least the 9:16 ones:

```
node scripts/render-draft.mjs output/<slug>/export/creatives/c2_9x16 [--video-start 7]
```

This writes `draft.mp4` in that folder. It cuts the real assets to the storyboard timing, adds slow zooms, captions in a top band, and a logo + button end card. It has no music. Scenes without an asset become a gradient with the caption.

- `--video-start` skips the part of a screen recording the brief says must not be shown.
- Check each draft: extract frames at a few timestamps with ffmpeg and read them. Look for captions covering UI and for anything listed in the negative prompt.
- Send the drafts with the report. Call them drafts; the final ads come from Muse.

## 9. Report

Write the report in the user's language (Vietnamese for this user). If the request came through Telegram, reply there. Include:

- references used: id, views, one line each;
- 3–5 DNA findings, including what must not be copied;
- each concept with its status, and for `needs_assets`, exactly what to film or capture;
- features seen in real screenshots that the listing does not confirm;
- the export path, with `muse_batch.md` and the drafts attached (Telegram can send files).

Quote the `rca check` and `rca export` summary lines. Never claim a step passed unless `rca check` said OK.

## Lessons from real runs

- Competitor ads often show iPhone lock screens or licensed characters. Neither carries over to an Android app with its own art.
- Contact sheet labels sit in a strip above each frame. Status-bar detail is visible, so check it.
- Do not send keystrokes to GUI windows, because they may land in the user's chat apps. Use the CLI, and `scripts/muse.mjs` for Muse; it targets its own tab.
- Plain UI-only ads felt flat to the user. They want small stories with AI people and settings, text and music only, and enough scenes.
- First character photo came out as a studio AI portrait: grey backdrop, big glassy eyes, perfect symmetry. The user said "không thật". Causes: idealised words in the description ("large round eyes", "full lips") and a studio setup. Write ordinary features with 1–2 real quirks, such as a mole, uneven brows or a crooked tooth. The next try was real but plain, and the user wanted more appeal. Aim for a naturally pretty young creator or KOC: light makeup, styled hair, trendy outfit, flattering daylight, real skin. Characters stay adults (19–22 looking, age stated). Never make a teen character in revealing clothes, even if asked; explain and offer a young adult instead.
- Muse makes AI clips of hands and phones on request, but the phone screen it draws is not the real app. Keep real UI to `app` scenes.
