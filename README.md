# Rust Creative Analyzer

Công cụ chuẩn bị video mẫu để ChatGPT phân tích, rồi chuyển kết quả thành brief/prompt cho Muse AI. Đặc tả đầy đủ ở [docs/PLAN.md](docs/PLAN.md).

Máy không chạy AI local. Rust + FFmpeg lo phần dữ liệu, ChatGPT Web phân tích, Muse sản xuất video.

## Trạng thái

| Bước | Nội dung | Trạng thái |
|---|---|---|
| 1 | Lõi tiền xử lý (CLI): metadata, phân cảnh, frame, contact sheet, prompt Template A | ✅ |
| 2 | Kiểm tra JSON phân tích, prompt sửa lỗi, Creative DNA (Template B) | ✅ |
| 3 | Brief/prompt cho Muse (Template C), export JSON/CSV/TXT/MD | ⏳ |
| 4 | Giao diện desktop Tauri | ⏳ |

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
3. Build:
   ```powershell
   cargo build --release
   ```
   File chạy: `target\release\rca.exe`.

Thư viện Rust đều thuần Rust (serde, sha2, image, clap, thiserror), khai báo trong `Cargo.toml` của project.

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
6. Bước 3 sẽ tạo brief/prompt cho Muse từ `creative_dna.json` + profile.

Trạng thái check: `OK` hợp lệ, `OK*` hợp lệ nhưng có cảnh báo (vẫn dùng được), `LỖI` cần sửa, `CHƯA CÓ` chưa có file. Mã thoát là 2 nếu có file lỗi.

Profile mẫu nằm ở `examples/`. Không ghi tính năng chưa xác minh vào `verified_features`.

## Test

```powershell
cargo test
```

Test end-to-end tự tạo video giả bằng FFmpeg (3 cảnh đỏ/xanh/test pattern), kèm file trùng, file hỏng, file không tồn tại và tên tiếng Việt. Không có FFmpeg thì test này tự bỏ qua.
