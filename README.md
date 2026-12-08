# Rust Creative Analyzer

Công cụ chuẩn bị video mẫu để ChatGPT phân tích, rồi chuyển kết quả thành brief/prompt cho Muse AI. Đặc tả đầy đủ ở [docs/PLAN.md](docs/PLAN.md).

Máy không chạy AI local. Rust + FFmpeg lo phần dữ liệu, ChatGPT Web phân tích, Muse sản xuất video.

## Trạng thái

| Bước | Nội dung | Trạng thái |
|---|---|---|
| 1 | Lõi tiền xử lý (CLI): metadata, phân cảnh, frame, contact sheet, prompt Template A | ✅ |
| 2 | Import + kiểm tra JSON phân tích, gói Creative DNA (Template B) | ⏳ |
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
└── references/
    └── ref_3fa91c02be/           # ID cố định, lấy từ SHA-256 của file
        ├── package.json          # thông tin gói, cache key, cảnh báo
        ├── metadata.json         # FFprobe: thời lượng, kích thước, xoay, fps, audio
        ├── scene_list.json       # phân cảnh và các điểm cắt thô
        ├── frame_manifest.json   # frame ID ↔ timestamp ↔ cảnh
        ├── frames/frame_00001.jpg …
        ├── contact_001.jpg …     # lưới frame, mỗi ô ghi "#NN mm:ss.cc"
        ├── audio.mp3             # nếu bật --audio
        └── prompt.md             # prompt Template A, dán thẳng vào ChatGPT
```

## Quy trình thử tay (bước 0)

1. `rca preprocess` 3–5 video mẫu.
2. Với mỗi video: mở ChatGPT, dán nội dung `prompt.md`, đính kèm các `contact_*.jpg`. Nếu tài khoản cho đính kèm thì gửi luôn video gốc.
3. Lưu JSON ChatGPT trả về thành `analysis.json` trong thư mục `ref_…` tương ứng. Chạy lại preprocess không xóa file này.
4. Bước 2 sẽ thêm lệnh kiểm tra `analysis.json` và tạo gói Creative DNA.

## Test

```powershell
cargo test
```

Test end-to-end tự tạo video giả bằng FFmpeg (3 cảnh đỏ/xanh/test pattern), kèm file trùng, file hỏng, file không tồn tại và tên tiếng Việt. Không có FFmpeg thì test này tự bỏ qua.
