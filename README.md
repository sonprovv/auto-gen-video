# Rust Creative Analyzer

Công cụ chuẩn bị video mẫu để ChatGPT phân tích, rồi chuyển kết quả thành brief/prompt cho Muse AI. Đặc tả đầy đủ ở [docs/PLAN.md](docs/PLAN.md).

Máy không chạy AI local. Rust + FFmpeg lo phần dữ liệu, ChatGPT Web phân tích, Muse sản xuất video.

## Trạng thái

| Bước | Nội dung | Trạng thái |
|---|---|---|
| 1 | Lõi tiền xử lý (CLI): metadata, phân cảnh, frame, contact sheet, prompt Template A | ✅ |
| 2 | Kiểm tra JSON phân tích, prompt sửa lỗi, Creative DNA (Template B) | ✅ |
| 3 | Asset thật, brief cho Muse (Template C), kiểm tra, export JSON/CSV/TXT/MD | ✅ |
| 4 | Giao diện desktop Tauri (React) cho toàn bộ quy trình | ✅ |
| – | Skill Claude Code chạy tự động cả quy trình, tải mẫu bằng yt-dlp | ✅ |

## Cài đặt (không cài gì global ngoài Rust)

1. **Rust**: cài [rustup](https://rustup.rs) vào thư mục user. Bản GNU không cần Visual Studio Build Tools hay quyền admin:
   ```powershell
   rustup-init.exe -y --default-host x86_64-pc-windows-gnu --profile minimal
   ```
2. **FFmpeg portable**: tải vào `tools/ffmpeg` trong project (git bỏ qua thư mục này), không sửa PATH:
   ```powershell
   powershell -ExecutionPolicy Bypass -File scripts\setup-ffmpeg.ps1
   ```
   Chương trình tìm FFmpeg theo thứ tự: `--ffmpeg-dir`, biến `RCA_FFMPEG_DIR`, `tools/ffmpeg` cạnh file chạy hoặc ở thư mục cha, cuối cùng là `PATH`.
3. **llvm-mingw portable** (bắt buộc cho giao diện desktop). Không cần Visual Studio và không sửa PATH:
   ```powershell
   powershell -ExecutionPolicy Bypass -File scripts\setup-llvm-mingw.ps1
   ```
   Script này làm 3 việc:
   - tải llvm-mingw vào `tools/llvm-mingw`;
   - cài toolchain Rust `stable-x86_64-pc-windows-gnullvm` vào rustup của user, rồi chọn nó **chỉ cho thư mục này** bằng `rustup override`. Mặc định của máy giữ nguyên;
   - ghi `.cargo/config.toml` để Rust dùng clang, lld và dlltool của llvm-mingw. Git bỏ qua file này vì nó chứa đường dẫn tuyệt đối.

   Toolchain `windows-gnu` mặc định không dùng được cho Tauri vì thiếu dlltool. Ghép nó với dlltool của LLVM thì build script của Tauri bị crash.
4. **Node.js** (đã có trên máy) để build giao diện. Thư viện JS cài local trong `node_modules`:
   ```powershell
   npm install
   ```
5. Build. Các lệnh `npm run tauri` và `npm run cargo` đặt `tools/llvm-mingw/bin` và `~/.cargo/bin` lên đầu PATH **chỉ cho lệnh đó**, qua `scripts/with-toolchain.mjs`:
   ```powershell
   npm run cargo -- build --release -p rca-cli    # CLI: target\release\rca.exe
   npm run tauri -- build --no-bundle             # app desktop: target\release\rca-desktop.exe
   npm run tauri dev                              # chạy app ở chế độ phát triển
   npm run cargo -- test --workspace              # chạy test
   ```
   `npm run tauri build` (không có `--no-bundle`) sẽ tạo thêm bộ cài NSIS. Lần đầu chạy, Tauri tự tải NSIS vào `%LOCALAPPDATA%\tauri`.

   Có thể mở thẳng một project: `rca-desktop.exe D:\du_an`.

Thư viện của lõi và CLI đều thuần Rust (serde, sha2, image, clap, thiserror). App desktop thêm Tauri 2, plugin dialog và opener, cùng React + Vite cho giao diện.

## Giao diện desktop

App đi theo các bước ở thanh bên: **Video mẫu → Phân tích → Creative DNA → Asset & brief → Xuất gói Muse**. Mỗi bước có đánh dấu ✓ khi đã hợp lệ.

- Mỗi project là một thư mục, dùng chung định dạng với CLI. Có thể mở project tạo bằng `rca preprocess`, và ngược lại.
- Kéo thả video hoặc thư mục vào cửa sổ. Log tiến độ là thật, lấy trực tiếp từ Rust, và có nút hủy.
- Mỗi video có contact sheet bấm vào để phóng to, cùng các nút Copy prompt, Mở ChatGPT và Mở thư mục. Ô dán câu trả lời sẽ tự lưu và kiểm tra. Khi có lỗi thì hiện nút Copy prompt sửa lỗi.
- Profile nằm ở `profile.json` trong project. Có thể tạo từ mẫu, nhập file, hoặc mở để sửa.
- Bảng asset cho chỉnh loại và mô tả ngay trong app.
- Màn xuất gói có danh sách creative, mỗi cái có nút Copy prompt và Mở brief.
- Phần Cài đặt có thư mục FFmpeg và địa chỉ Muse. App không tự đoán dịch vụ Muse.

App chỉ đọc và ghi file trong project đang mở. Nó chỉ mở được 2 địa chỉ cố định là ChatGPT và địa chỉ Muse bạn đã nhập. Không gửi gì tự động.

## Chạy tự động bằng Claude Code (skill)

Skill [`.claude/skills/creative-analyzer`](.claude/skills/creative-analyzer/SKILL.md) cho Claude Code chạy trọn quy trình: tải video mẫu, preprocess, phân tích, Creative DNA, brief, kiểm tra và sửa lỗi, rồi export. Claude tự đọc contact sheet và đóng vai ChatGPT Web. Kết quả vẫn phải qua `rca check` như khi dán từ ChatGPT.

Ví dụ yêu cầu: *"Chạy creative analyzer cho app Cutie Charge, mẫu lấy 5 video từ https://www.tiktok.com/@batteryicon"*.

Tải video mẫu dùng `scripts/fetch-refs.mjs`, cần yt-dlp. Script tìm yt-dlp theo thứ tự: biến `RCA_YTDLP`, `tools/yt-dlp/`, rồi `PATH`. Cài bản portable vào `tools/yt-dlp` (không cài global):

```powershell
powershell -ExecutionPolicy Bypass -File scripts\setup-ytdlp.ps1
node scripts\fetch-refs.mjs https://www.tiktok.com/@kenh --list --scan 30   # xem danh sách và lượt xem
node scripts\fetch-refs.mjs https://www.tiktok.com/@kenh --out output\mau --ids 123,456
node scripts\fetch-refs.mjs https://www.tiktok.com/@kenh --out output\mau --count 5   # lấy 5 video nhiều view nhất
```

Mỗi thư mục tải về có `refs.json` ghi lượt xem và tiêu đề của từng video.

Dựng video nháp cho một creative đã export (cần `--copy-assets`). Script cắt asset thật theo storyboard, thêm zoom, chữ và end card, không có nhạc:

```powershell
node scripts\render-draft.mjs output\du_an\export\creatives\c2_9x16 --video-start 7
```

Kết quả nằm ở `draft.mp4` trong thư mục creative. `--video-start` bỏ qua đoạn đầu của video quay màn hình.

## Gửi Muse

Muse (muse.ai) là agent cá nhân của Meta, không có API công khai. Điều khoản của nó yêu cầu có người duyệt, nên tool không tự gửi.

Mỗi lần export có thêm `export/muse_batch.md`: một tin nhắn cho cả lô creative. Dán phần dưới dòng `---` vào Muse, rồi đính kèm mọi file trong `export/assets`. Trong app, nút **Copy cả lô cho Muse** chép sẵn phần đó.

Xem từng dự án đang ở bước nào và cần làm gì tiếp:

```powershell
node scripts\status.mjs                  # mọi dự án
node scripts\status.mjs output\du_an     # một dự án
```

Chấm video Muse trả về (để MP4 trong `export/muse_videos`). Lệnh đầu đo tỷ lệ, độ dài, âm thanh và cắt ảnh từng cảnh vào `export/review`. Người hoặc Claude xem ảnh rồi điền `pass`, `fail` hoặc `unsure` vào `review.json`. Lệnh sau viết bản tổng kết và `export/muse_fixes.md`, mỗi video lỗi một tin nhắn yêu cầu sửa:

```powershell
node scripts\review-video.mjs output\du_an
node scripts\review-video.mjs output\du_an --finish
```

`scripts/muse.mjs` ghi lại tin đã gửi trong `export/muse_log.json` và không gửi trùng.

Cảnh nào chưa có footage thì brief ghi `fallback_asset_id` (asset tạm). Muse dùng asset này để làm bản đầu ngay; có footage thật thì làm lại.

## Dùng

```powershell
# Xem metadata một video
rca probe "D:\mau\video1.mp4"

# Tiền xử lý cả thư mục (quét đệ quy mp4/mov/mkv/webm/m4v)
rca preprocess "D:\mau" -o output\app_edge --mode app-ads
rca preprocess "D:\tiktok" -o output\kenh_asmr --mode tiktok --audio
```

Tùy chọn chính:

| Tham số | Mặc định | Ý nghĩa |
|---|---|---|
| `--scene-threshold` | 0.30 | Ngưỡng phát hiện chuyển cảnh (0–1) |
| `--fps` | 1 | Số frame lấy đều mỗi giây |
| `--max-frames` | 48 | Số frame tối đa mỗi video |
| `--cols` / `--rows` | 3 / 3 | Bố cục contact sheet |
| `--workers` | 2 | Số video xử lý song song |
| `--audio` | tắt | Tách `audio.mp3` để gửi kèm ChatGPT |
| `--force` | tắt | Bỏ cache, xử lý lại |

Video hỏng, không đọc được hoặc trùng nội dung (cùng SHA-256) được báo riêng, không làm dừng cả batch. Chạy lại với cùng cài đặt sẽ lấy từ cache. Mã thoát là 2 nếu có video lỗi.

## Kết quả

```text
output/app_edge/
├── preprocess_report.json        # trạng thái từng video
├── check_report.json             # kết quả rca check
├── dna_prompt.md / dna_request.json
├── creative_dna.json             # bạn lưu từ ChatGPT
├── assets/manifest.json          # rca assets
├── briefs_prompt.md / briefs_request.json / briefs.json
├── export/                       # rca export: muse_input.json, prompts.csv/txt, creatives/, assets/
└── references/
    └── ref_3fa91c02be/           # ID cố định, lấy từ SHA-256 của file
        ├── package.json          # thông tin gói, cache key, cảnh báo
        ├── metadata.json         # FFprobe: thời lượng, kích thước, xoay, fps, audio
        ├── scene_list.json       # phân cảnh và các điểm cắt thô
        ├── frame_manifest.json   # frame ID ↔ timestamp ↔ cảnh
        ├── frames/frame_00001.jpg …
        ├── contact_001.jpg …     # lưới frame, mỗi ô ghi "#NN mm:ss.cc"
        ├── audio.mp3             # nếu bật --audio
        ├── prompt.md             # prompt Template A, dán thẳng vào ChatGPT
        ├── analysis.json         # bạn lưu từ ChatGPT
        ├── analysis_check.json   # kết quả rca check
        └── analysis_fix_prompt.md  # chỉ có khi JSON lỗi
```

## Quy trình

1. **Tiền xử lý**: `rca preprocess <thư mục video> -o output\du_an --mode app-ads`.
2. **Phân tích từng video**: mở ChatGPT, dán `prompt.md`, đính kèm các `contact_*.jpg`. Nếu tài khoản cho đính kèm thì gửi luôn video gốc.
3. **Lưu kết quả**: dán câu trả lời vào `analysis.json` (hoặc `analysis.txt`) trong thư mục `ref_…` tương ứng. Có ```json hay chữ thừa cũng được, tool tự gỡ và giữ bản gốc ở `analysis.raw.txt`. Chạy lại preprocess không xóa file này.
4. **Kiểm tra**: `rca check output\du_an`. Lệnh này kiểm tra schema, `video_id`/`mode` đúng thư mục, timeline tăng dần, không chồng lấn, không vượt thời lượng, frame ID có thật, cảnh khớp thời gian của frame dẫn chứng, và audio có được mô tả khi chưa nghe không. File lỗi sẽ có `analysis_fix_prompt.md`: gửi lại ChatGPT, lưu đè rồi check lại.
5. **Creative DNA**: `rca dna output\du_an --profile examples\app_profile.example.json [--concepts 3]`. Lệnh tạo `dna_prompt.md` từ các phân tích hợp lệ. Lưu JSON trả về thành `creative_dna.json` ở thư mục project rồi `rca check` lần nữa. Lệnh check kiểm tra reference ID, pattern ID, concept trùng, và số concept so với yêu cầu.
6. **Asset thật**: `rca assets output\du_an D:\asset_app`. Lệnh quét logo, screenshot, video quay màn hình vào `assets\manifest.json`, ID lấy theo tên file. Nên điền `description` cho từng asset: ChatGPT chỉ biết asset qua mô tả. Quét lại không mất phần đã sửa.
7. **Brief cho Muse**: `rca briefs output\du_an --profile app.json [--duration 15] [--ratios 9:16,16:9,1:1] [--concepts c1,c2] [--language en]`. Lệnh tạo `briefs_prompt.md` (Template C), mỗi concept một brief. Lưu JSON trả về thành `briefs.json` rồi `rca check`. Check bắt lỗi:
   - timeline phải nối liền từ 0 tới đúng thời lượng
   - asset/concept/pattern/reference ID có thật
   - không có brief "ready" nào thiếu asset, hoặc có cảnh demo mà không dùng screenshot/quay màn hình thật
   - thiếu brief cho concept đã yêu cầu

   Ngoài ra còn cảnh báo khi nhắc giá/ưu đãi mà profile không có `pricing`, và khi thiếu ghi chú bố cục theo tỷ lệ.
8. **Export**: `rca export output\du_an [--copy-assets]`. Mỗi brief tách thành từng tỷ lệ (3 concept × 3 tỷ lệ = 9 video), ghi vào `export\`:
   - `muse_input.json`
   - `prompts.csv` (UTF-8 BOM, mở bằng Excel không lỗi font, chặn formula injection)
   - `prompts.txt`
   - `creatives\<id>\prompt.txt | storyboard.json | brief.md`
   - `assets\` nếu bật `--copy-assets`

   Bạn tự copy prompt và đính kèm asset trên Muse. Tool không tự gửi đơn có phí.

Trạng thái check: `OK` hợp lệ, `OK*` hợp lệ nhưng có cảnh báo (vẫn dùng được), `LỖI` cần sửa, `CHƯA CÓ` chưa có file. Mã thoát là 2 nếu có file lỗi.

Profile mẫu nằm ở `examples/`. Không ghi tính năng chưa xác minh vào `verified_features`.

## Test

```powershell
cargo test
```

Test end-to-end tự tạo video giả bằng FFmpeg (3 cảnh đỏ/xanh/test pattern), kèm file trùng, file hỏng, file không tồn tại và tên tiếng Việt. Không có FFmpeg thì test này tự bỏ qua.
