# Sending to Muse from the user's Chrome

Muse (muse.ai) is Meta's personal agent. It has no public API, and its terms require a person to review actions, so **pressing Send always needs the user's approval for that message**.

The user wants you to paste into Muse yourself. `scripts/muse.mjs` drives their Chrome through the Playwright MCP Bridge extension, using the token in the gitignored `.env`.

Two files next to the export keep track: `muse_thread.txt` (the chat) and `muse_log.json` (what was sent). `steps` marks sent messages with `[sent]`.

- **List the messages.**
  ```
  node scripts/muse.mjs steps output/<slug>/export/muse_characters.md
  ```
  Use `muse_batch.md` for the video batch (one message).
- **Draft.**
  ```
  node scripts/muse.mjs draft <file> --step N [--attach f1,f2] --shot <scratch>/draft.png
  ```
  This opens a new Muse tab, attaches the files, fills the box, and leaves the tab open without sending. For the batch, pass the folder: `--attach output/<slug>/export/assets`.
- **Chat.** Each project gets its own Muse chat.
  - The first message goes to a new chat: add `--thread new` (https://muse.ai/thread/new).
  - After that send, the chat URL is saved in `export/muse_thread.txt`. Later `draft` runs on files in that folder reuse it by themselves.
  - `read output/<slug>/export` and `download` find it too. `--thread <URL>` overrides it.
- **Ask on Telegram.** Name the exact message, e.g. "Gửi bước 1/4 (ảnh gốc nhân vật mai) vào Muse?". Approval covers only what you named. "gửi hết" covers the steps you listed in that question.
- **Send once approved.** Rerun the same draft command with `--send`. If the user pressed Send in the tab instead, log it, with the chat URL the first time:
  ```
  node scripts/muse.mjs sent <file> --step N [--thread https://muse.ai/thread/...]
  ```
  The script refuses a message that is already in the log, because a duplicate makes Muse redo the work. Pass `--again` only when the user wants it sent twice. On `NOT SENT`, `read` the chat first: the message may have gone through.
- **Wait for Muse.**
  ```
  node scripts/muse.mjs read output/<slug>/export --chars 3000 --shot <scratch>/muse.png
  ```
  Look at the screenshot. Character steps go strictly in order: check each photo and sheet before drafting the next step. Redo a photo that looks like a real or famous person, or that drifts from the description.
- **Get the videos.**
  ```
  node scripts/muse.mjs download output/<slug>/export/muse_videos
  ```
  Files are named by creative and content, so running it again only adds new versions.

  Muse often streams media only to the user's own tab: a second tab shows "Không tìm thấy video" (video not found) and the download finds nothing. Then ask the user either to close their Muse tab and retry, or to save the MP4s into that folder themselves.
- **Review** the videos: `references/review.md`.

**Tabs.** Every run opens a tab. `read` and `download` close theirs; `draft` leaves its tab open for review. Do not loop runs. The user dislikes a pile of tabs. They are also on a VPN, so Muse loads slowly: wait instead of rerunning.
