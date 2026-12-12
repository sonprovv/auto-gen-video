# Reviewing Muse's videos

Do this for every batch that comes back, before showing the user anything as finished. Slips are easy to miss when you only glance at a video: a changed caption, an invented app screen, a character whose face drifts between shots.

## 1. Prepare

```
node scripts/review-video.mjs output/<slug>
```

It reads `export/muse_videos` (`--videos <dir>` for another folder), takes the newest file per creative, measures size, length, sound and black parts, and writes `export/review/<creative>/`:

- `sheet_NN.jpg`: three frames per storyboard scene, labelled `#scene source time`;
- `review.json`: measured `issues`, plus an open verdict per scene, per acceptance criterion and for `must_not_show`.

Files it cannot match are listed. Look at a frame of each, then rerun with `--map "file.mp4=c1_9x16"`.

## 2. Look and fill in the verdicts

Read every sheet, and for story mode the character photos in the chat too (`muse.mjs read ... --shot`). Then set each `verdict` in `review.json` to `pass`, `fail` or `unsure`. `fail` and `unsure` need a `note`.

- **Scenes.** Compare with `expected` and read the caption letter by letter against `caption`. A scene that starts up to half a second early or late is fine.
- **App scenes.** The UI must be the attached screenshot or recording, not a redrawn version. Compare it with the file in `export/assets`.
- **Characters.** Same face, hair and outfit in all their scenes and in the character sheet.
- **`must_not_show`.** Go through the list item by item.
- **`frozen_from_sec`** is only a hint. A still end card is normal; a frozen AI shot is a fail.
- **`unsure`** is the honest verdict for what stills cannot show: motion, music, whether someone speaks. Do not turn it into a pass.

Write `fail` notes in English, saying what is seen and where ("the caption reads 'Cuttie Charge'"). They go to Muse word for word, together with the expected scene. Write `unsure` notes in the user's language; only the user reads them.

## 3. Finish

```
node scripts/review-video.mjs output/<slug> --finish
```

It refuses open verdicts, then writes:

- `export/review/summary.md`, in Vietnamese, for the report;
- `export/muse_fixes.md`, one correction message per failed video.

Send the user the videos that passed, the summary, and the `unsure` points as questions. Offer the fixes the same way as any Muse message (`references/muse.md`): `draft output/<slug>/export/muse_fixes.md --step N`, ask, then `--send`.

When the new versions arrive, download and prepare again. Verdicts of unchanged videos are kept; a new version starts open. After two failed rounds on the same point, stop asking Muse for it. Change the brief instead (a simpler shot, or a real asset), and tell the user why.
