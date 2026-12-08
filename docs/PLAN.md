# Rust Creative Analyzer — Project Plan

> Version 1.0 | 08/12/2026 | Windows desktop | Đặc tả triển khai MVP

## 1. Mục tiêu

Xây dựng phần mềm phân tích danh sách video mẫu và chuyển kết quả thành danh sách creative brief/prompt có thể đưa sang Muse AI để sản xuất video. Hỗ trợ hai use case: TikTok (satisfying, ASMR, affiliate, trend) và quảng cáo ứng dụng Android/iOS trên Google Ads App Campaign.

**Nguyên tắc chốt:** Rust quản lý dữ liệu và tiền xử lý; ChatGPT Web hiểu video và đề xuất nội dung; Muse AI sản xuất video. Không cài model AI local, không tự dựng video quảng cáo, không huấn luyện model, không xây dựng trình chỉnh sửa video.

Phần mềm kết thúc ở bước xuất brief/prompt/storyboard/asset. Muse là công đoạn bên ngoài. MVP sử dụng bàn giao thủ công giữa các dịch vụ web; tự động hóa hoàn toàn chỉ triển khai nếu có giao diện tích hợp chính thức phù hợp.

## 2. Kiến trúc tổng thể

```mermaid
flowchart TD
    A[List video mẫu] --> C[Rust + FFmpeg / FFprobe]
    B[App Profile hoặc TikTok Profile] --> E[ChatGPT Web]
    C --> D[Analysis package: frames, metadata, prompt]
    D --> E
    E --> F[JSON phân tích từng video]
    F --> G[Creative DNA + danh sách ý tưởng]
    G --> H[Rust kiểm tra và xuất Muse package]
    H --> I[Muse AI: sản xuất video]
    I --> J[Người dùng nhận và duyệt video]
```

| Thành phần | Nhiệm vụ |
|---|---|
| Tauri 2 + React + TypeScript | Desktop UI, kéo thả, preview, quản lý project |
| Rust + Tokio | Điều phối pipeline, tiến trình FFmpeg, kiểm tra JSON, job queue |
| FFmpeg + FFprobe | Metadata, thumbnail, phát hiện chuyển cảnh, trích frame, audio tùy chọn |
| SQLite + Serde | Lưu project, kết quả, trạng thái, schema và phiên bản |
| ChatGPT Web | Phân tích video, tổng hợp phong cách, lập brief, storyboard, prompt |
| Muse AI | Tạo video từ brief, ảnh, logo, video demo và tùy chọn người dùng |

Không yêu cầu Python, CUDA inference, Qwen, Whisper, YOLO, OCR model riêng, VieNeu, ComfyUI hoặc engine sinh video. Không cần ADB trong MVP; nhận clip demo/screenshot app do người dùng cung cấp.

## 3. Dữ liệu đầu vào

### 3.1. Video tham khảo

- Kéo thả nhiều file MP4, MOV, MKV, WebM hoặc cả thư mục.
- Preview, thumbnail, thời lượng, tỷ lệ, độ phân giải, trạng thái phân tích.
- Cho phép bật/tắt từng video, gắn tag, ghi chú, loại trùng bằng SHA-256.
- Video lỗi hoặc định dạng không đọc được phải báo riêng, không làm hỏng batch.
- Chỉ dùng nguồn có quyền sử dụng; học cấu trúc/phong cách, không sao chép nguyên video, nhân vật, nhạc hay thương hiệu đối thủ.

### 3.2. App Profile

| Trường | Bắt buộc |
|---|---|
| Tên app, mô tả ngắn | Có |
| Package name / URL CH Play | Không, nhưng nên có |
| Tính năng thật và lợi ích | Có |
| Đối tượng, quốc gia, ngôn ngữ | Có mặc định, được chỉnh |
| Logo, screenshot, clip demo UI | Nên có ít nhất một asset thật |
| CTA, màu thương hiệu, điều không được nói | Tùy chọn |
| Giá, trial, subscription | Chỉ cung cấp khi cần và đã xác minh |

Lưu profile để tái sử dụng cho nhiều batch. Không giả định app có tính năng chỉ vì video mẫu có tính năng đó. Không gửi tài khoản, khóa API, dữ liệu người dùng, thông báo cá nhân hoặc mã bí mật trong screenshot.

### 3.3. TikTok Profile

Tên kênh, chủ đề, đối tượng, phong cách, ngôn ngữ, mục tiêu (giữ chân/affiliate), sản phẩm nếu có, thời lượng và tỷ lệ. Mặc định 4 brief/ngày, video dọc 9:16, 30 giây; đây là preset sản xuất, không phải yêu cầu bắt buộc của TikTok.

## 4. Pipeline chi tiết

### Stage 1 — Import & tiền xử lý tự động (Rust)

1. Kiểm tra file, tính hash, tạo ID ổn định.
2. FFprobe lấy duration, width, height, rotation, fps, codec, audio streams.
3. FFmpeg phát hiện chuyển cảnh bằng scene score; ngưỡng khởi đầu 0.30 (cấu hình được). Luôn bổ sung frame lấy mẫu đều để không bỏ qua video một cảnh.
4. Trích frame ở đầu, giữa, cuối cảnh; bổ sung frame định kỳ 1 FPS, tăng 2–5 FPS ở đoạn chuyển động nhanh khi cần. Giới hạn số frame theo batch; giữ timestamp từ video gốc.
5. Tạo contact sheet có timestamp hiển thị trên ảnh; mặc định 3x3 hoặc 4x3, giữ tỷ lệ ảnh, tách sheet nếu chữ quá nhỏ. Giữ ảnh riêng có độ phân giải cao để xem UI/OCR chi tiết.
6. Tạo metadata JSON, scene list và prompt phân tích. Tùy chọn tách audio WAV/MP3 để người dùng gửi riêng nếu ChatGPT hỗ trợ; không tự phiên âm local.
7. Cache theo hash + preprocessing version + settings. Không giải nén toàn bộ frame của mọi video vào RAM.

Ví dụ FFmpeg (chạy bằng `std::process::Command` hoặc `tokio::process::Command`, truyền argument riêng, không ghép shell từ input):

```powershell
ffprobe -v error -show_format -show_streams -of json input.mp4
ffmpeg -i input.mp4 -vf "select='gt(scene,0.30)',showinfo" -an -f null NUL
ffmpeg -i input.mp4 -vf "fps=1,scale=720:-2" -q:v 3 frames/frame_%05d.jpg
ffmpeg -i input.mp4 -vn -ac 1 -ar 16000 audio.wav
```

Lưu ý: tên frame tuần tự không tự chứng minh timestamp chính xác; lưu PTS/thời gian của frame trích xuất và ánh xạ rõ trong manifest. Xử lý rotation, VFR, video không có audio, video dài hoặc phân cảnh mờ.

### Stage 2 — Phân tích từng video bằng ChatGPT Web

- Nếu tài khoản hỗ trợ đính kèm MP4, gửi video gốc cùng metadata và contact sheet khi cần.
- Nếu upload video không hoạt động hoặc phân tích thiếu chi tiết, gửi ảnh/frame + timestamp + metadata; audio hoặc transcript là tùy chọn.
- Người dùng bấm Copy Prompt / Open ChatGPT / Open Analysis Package; tự upload và gửi. Khi có kết quả, copy hoặc tải JSON rồi import vào Rust.
- Mỗi video có một kết quả độc lập. Có thể gộp nhóm nhỏ nếu không vượt giới hạn upload/context; phải giữ ID rõ ràng.
- Không tự động scrape phản hồi ChatGPT Web, không thu thập cookie/token, không vượt giới hạn sử dụng. Nếu cần unattended automation, triển khai adapter API chính thức (phí riêng) sau này.

Nội dung phân tích:

| Nhóm | Dữ liệu |
|---|---|
| Timeline | Thời gian bắt đầu/kết thúc, phân cảnh, chuyển cảnh |
| Chủ thể | Người/vật/sản phẩm, vị trí, hành động |
| Hình ảnh | Màu, ánh sáng, background, bố cục, text overlay |
| Camera | Góc, chuyển động, zoom, crop (khi quan sát được) |
| Audio | Lời thoại, âm nhạc, hiệu ứng, khoảng lặng nếu có bằng chứng |
| Creative | Hook, USP, demo, CTA, phong cách, nhịp dựng |
| TikTok | Highlight, hành động satisfying, loop, nhịp giữ chân ước lượng |
| Quảng cáo | Cách giới thiệu lợi ích, bố cục app UI, CTA, thông điệp |
| Độ tin cậy | Bằng chứng frame/timestamp, phần chưa quan sát được |

Không suy ra chính xác hành động nhanh, audio hoặc camera từ một ảnh tĩnh. Nếu thiếu dữ liệu, trả null/unknown và yêu cầu bổ sung frame ở đoạn liên quan. Không khẳng định creative hiệu quả chỉ dựa trên hình ảnh.

### Stage 3 — Tổng hợp Creative DNA

Khi có các analysis hợp lệ, Rust tạo gói tổng hợp cho ChatGPT. ChatGPT trả về:

- Các pattern lặp lại và các reference ID liên quan.
- Nhóm phong cách, loại hook, cách trình diễn sản phẩm, thời lượng và nhịp dựng.
- Đặc điểm có thể chuyển sang app/kênh mới; đặc điểm không phù hợp hoặc không có quyền tái sử dụng.
- Các ý tưởng khác biệt, không chỉ đổi màu/tỷ lệ.
- Hai chiến lược: `reference_to_creative` (mỗi mẫu tạo một hay nhiều concept mới), `reference_fusion` (tổng hợp nhiều mẫu).

### Stage 4 — Tạo danh sách Muse brief/prompt

ChatGPT kết hợp Creative DNA với profile thật, số creative, tỷ lệ, thời lượng, ngôn ngữ và asset manifest để tạo danh sách brief độc lập. Mỗi brief có hook, mục tiêu, timeline, hình ảnh, hướng camera, nhạc/voice nếu cần, text overlay chính xác, CTA, asset ID, điều cấm và tiêu chí nghiệm thu. Prompt tiếng Anh mặc định; phần chữ/voice dùng ngôn ngữ target; có thể xuất prompt tiếng Việt.

Chỉ yêu cầu Muse dùng clip/screenshot app thật cho phần demo. Không tạo UI giả, giá/ưu đãi giả, kết quả phi thực tế hay logo của đối thủ. Nếu thiếu asset cần thiết thì ghi `needs_assets`, không coi là ready.

### Stage 5 — Validate & Export (Rust)

- Kiểm tra JSON schema, version, ID duy nhất, reference/asset ID tồn tại.
- Kiểm tra scene timeline tăng dần, không âm, không chồng lấn ngoài chủ ý và không vượt duration.
- Kiểm tra số lượng brief, tỷ lệ, ngôn ngữ, thời lượng, trạng thái asset.
- Đưa nội dung lỗi vào `needs_review`; tạo prompt sửa JSON chỉ cho mục lỗi, giữ nguyên kết quả đúng.
- Preview toàn bộ danh sách, sửa text/brief thủ công, copy từng prompt, export TXT/JSON/CSV/Markdown và folder asset.
- Không tự gửi đơn có phí, không tự đăng YouTube/TikTok hay tạo campaign.

## 5. Preset Google Ads App Campaign

Theo tài liệu Google Ads, độ dài video khuyến nghị 10–60 giây, có ba tỷ lệ ngang/dọc/vuông; video cần được đưa lên YouTube trước khi sử dụng làm asset. Video là asset tùy chọn nhưng nên chuẩn bị đủ các tỷ lệ. Đây là thông số dành cho App Campaign, không áp dụng cứng cho mọi loại chiến dịch.

| Tỷ lệ | Kích thước output đề xuất | Thời lượng mặc định |
|---|---:|---:|
| Dọc 9:16 | 1080×1920 | 15 giây |
| Ngang 16:9 | 1920×1080 | 15 giây |
| Vuông 1:1 | 1080×1080 | 15 giây |

Preset 9 video/app: 3 concept khác biệt × 3 tỷ lệ. Có thể thay đổi sang 15/20/30 giây tùy concept; không bắt buộc tạo mọi tổ hợp. Ưu tiên hook mạnh và app xuất hiện sớm.

| Timeline 15s | Nội dung |
|---|---|
| 0–3s | Hook trực quan, lợi ích chính |
| 3–9s | Demo app thật, thao tác dễ hiểu |
| 9–12s | USP / kết quả thực tế |
| 12–15s | Tên/logo app, CTA rõ ràng |

Đây là cấu trúc gợi ý, không phải quy định Google. Kiểm tra text đủ lớn, tránh vùng UI che khuất, âm thanh/nhạc có quyền sử dụng, không hứa hẹn sai. Đối chiếu chính sách quảng cáo trước khi upload.

## 6. Muse AI: bàn giao sản xuất

Nếu dịch vụ người dùng sử dụng là **1Muse.app**, FAQ công khai nêu video 15 giây đến 10 phút tùy gói và hỗ trợ 9:16, 16:9, 1:1, 4:5; nhận mô tả, ảnh/logo/video mẫu, sản xuất và bàn giao MP4. Như vậy 15/20/30 giây phù hợp về khoảng thời lượng và tỷ lệ, nhưng phải kiểm tra quyền sử dụng, giới hạn file và gói cụ thể. 1Muse còn hiển thị chức năng kết nối agent có phê duyệt của chủ tài khoản; chưa xác minh contract API, không giả định tự động hóa đã hoạt động.

- MVP: Copy Prompt → Open Muse → người dùng chọn duration/ratio/voice, đính kèm asset và duyệt gửi.
- Tùy chọn giai đoạn sau: adapter chính thức của đúng nhà cung cấp Muse, pairing có phê duyệt, quản lý job ID, không gửi trùng, giới hạn ngân sách/số đơn, trạng thái thất bại.
- Không hardcode Muse là sản phẩm Meta hay 1Muse cho đến khi xác nhận URL/dịch vụ. Schema xuất là định dạng nội bộ, không phải API schema của Muse.
- Nếu dùng 1Muse gói Free, website ghi video công khai và có end-card thương hiệu; cân nhắc quyền riêng tư và thời lượng thực tế trước khi dùng quảng cáo.
- Khi nhận MP4: người dùng kiểm tra đúng tính năng app, chữ/logo, audio, tỷ lệ, thời lượng và quyền thương mại. Có thể dùng FFprobe kiểm tra thông số file nhận về trong một tính năng tùy chọn, không render lại.

## 7. Schema dữ liệu (ví dụ minh họa)

### 7.1. `reference_analysis.json`

```json
{
  "schema_version": "1.0",
  "video_id": "ref_001",
  "mode": "app_ads",
  "duration_sec": 15,
  "coverage": {"frames": true, "audio": false, "full_video": false},
  "summary": "Quảng cáo minh họa điện thoại phát sáng",
  "scenes": [
    {
      "id": "s01",
      "start_sec": 0,
      "end_sec": 3,
      "subjects": ["smartphone"],
      "action": "Thiết bị xuất hiện trên nền đen",
      "camera": "unknown",
      "visual_style": ["neon", "dark background"],
      "overlay_text": null,
      "audio_description": null,
      "role": "hook",
      "evidence": ["frame_00001", "frame_00003"],
      "confidence": "medium"
    }
  ],
  "creative_patterns": ["visual reveal"],
  "limitations": ["Chưa phân tích audio", "Ví dụ minh họa chỉ chứa một cảnh"]
}
```

Khi chạy thật, schema yêu cầu các scene bao phủ phạm vi đã phân tích hoặc ghi rõ khoảng thời gian chưa quan sát.

### 7.2. `app_profile.json`

```json
{
  "app_id": "edge_lighting_demo",
  "name": "Edge Lighting (example)",
  "store_url": null,
  "verified_features": ["Tùy chỉnh hiệu ứng viền điện thoại"],
  "target_language": "en",
  "cta": "Download Now",
  "asset_ids": ["logo_01", "screen_demo_01"],
  "prohibited_claims": ["Không khẳng định tính năng chưa xác minh"]
}
```

### 7.3. `muse_input.json`

```json
{
  "schema_version": "1.0",
  "project_id": "project_001",
  "mode": "app_ads",
  "creatives": [
    {
      "creative_id": "creative_001",
      "concept_id": "concept_neon_reveal",
      "reference_ids": ["ref_001"],
      "title": "Neon Reveal",
      "duration_sec": 15,
      "aspect_ratio": "9:16",
      "language": "en",
      "asset_ids": ["logo_01", "screen_demo_01"],
      "storyboard": [
        {"start": 0, "end": 3, "role": "hook", "visual": "Neon phone reveal"},
        {"start": 3, "end": 9, "role": "demo", "visual": "Use screen_demo_01 exactly"},
        {"start": 9, "end": 12, "role": "benefit", "visual": "Show verified lighting customization"},
        {"start": 12, "end": 15, "role": "cta", "visual": "Logo and Download Now"}
      ],
      "prompt": "Create a 15-second vertical ad. Open with a neon phone reveal. Use the supplied real app screen recording to show verified edge lighting customization. Finish with the supplied logo and Download Now. Keep text legible and avoid inventing app UI or features.",
      "negative_prompt": "No fake UI, competitor logo, unsupported claims or distorted text.",
      "status": "needs_review"
    }
  ]
}
```

Trong JSON thật, dùng enum mode/status, số giây hữu hạn, schema version và kiểm tra asset manifest. Các ID, app và kịch bản ở trên chỉ minh họa.

## 8. Prompt template cho ChatGPT Web

### Template A — Analyze one reference

```text
Bạn là chuyên gia phân tích video creative. Phân tích video/ảnh tôi cung cấp.
Video ID: {{video_id}}
Chế độ: {{mode}}
Metadata và frame manifest: {{metadata}}

Mô tả từng cảnh theo timestamp: chủ thể, hành động, camera, bố cục,
màu sắc, ánh sáng, text, chuyển cảnh, audio nếu có thể xác minh.
Xác định hook, demo, USP, CTA hoặc highlight/loop cho TikTok.
Phân biệt dữ kiện quan sát được với suy luận. Dẫn frame ID làm bằng chứng.
Không bịa lời thoại, thời điểm, hiệu suất quảng cáo hoặc chi tiết ngoài dữ liệu.
Nếu thiếu thông tin, trả null/unknown và liệt kê limitations.
Chỉ trả JSON phù hợp schema được cung cấp, không thêm Markdown.
```

### Template B — Creative DNA

```text
Tổng hợp các analysis JSON đã cung cấp. Giữ nguyên reference ID.
Tìm pattern hook, nhịp cảnh, camera, màu, typography, demo và CTA.
Chia nhóm phong cách, chỉ ra pattern nào phù hợp với profile mục tiêu.
Phân biệt đặc điểm quan sát được với giả thuyết hiệu quả; không dự báo viral.
Đề xuất concept mới khác nhau, không sao chép nguyên cảnh hoặc tài sản đối thủ.
Chỉ trả creative_dna JSON theo schema.
```

### Template C — Muse prompt batch

```text
Dựa trên Creative DNA, profile, asset manifest và yêu cầu bên dưới,
tạo {{creative_count}} brief video độc lập cho Muse AI.
Mode={{mode}}; duration={{duration}}; ratio={{ratio}}; language={{language}}.
Mỗi brief phải có concept, hook, storyboard có timestamp, hướng hình ảnh,
text/voice, CTA, reference_ids, asset_ids, prompt và tiêu chí nghiệm thu.
Chỉ dùng các tính năng đã xác minh; demo dùng đúng asset app thật.
Không bịa giá, trial, claim hoặc hiệu suất. Không sao chép thương hiệu mẫu.
Nếu thiếu asset, đánh dấu needs_assets. Tổng thời lượng phải đúng yêu cầu.
Chỉ trả JSON theo schema muse_input được cung cấp.
```

Mỗi template lưu thành file riêng và có version; UI cho phép sửa, reset mặc định và copy.

## 9. UI/UX

| Màn hình | Tính năng chính |
|---|---|
| Dashboard | Project gần đây, trạng thái, tạo project |
| Reference Videos | Kéo thả, preview, metadata, chọn video, preprocess |
| App/TikTok Profiles | Lưu profile, asset, tính năng xác minh |
| Analysis Workspace | Contact sheet, Copy Prompt, Open ChatGPT, Import JSON, lỗi schema |
| Creative DNA | Xem pattern, chọn chiến lược và concept |
| Creative Output | Danh sách prompt, storyboard, asset, Copy Prompt, Open Muse, Export All |
| Settings | FFmpeg path, output path, worker limit, provider URL, template, mặc định |

Luồng chính: New Project → chọn App Ads/TikTok → import reference và profile → Analyze → bàn giao ChatGPT → Import Results → Generate Briefs → Export Muse Package.

Có progress thật từ Rust, cancel job, resume, retry từng video; không dùng progress giả. ChatGPT/Muse có trạng thái chờ người dùng, không giả báo completed trước khi nhận kết quả.

## 10. Cấu trúc source code đề xuất

```text
RustCreativeAnalyzer/
├── src/                         # React / TypeScript UI
│   ├── pages/
│   ├── components/
│   ├── hooks/
│   └── types/
├── src-tauri/
│   ├── Cargo.toml
│   ├── tauri.conf.json
│   └── src/
│       ├── main.rs
│       ├── commands.rs
│       ├── video/
│       │   ├── ffmpeg.rs
│       │   ├── metadata.rs
│       │   ├── scene_detector.rs
│       │   ├── frame_sampler.rs
│       │   └── contact_sheet.rs
│       ├── ai/
│       │   ├── provider.rs
│       │   ├── chatgpt_handoff.rs
│       │   ├── prompt_builder.rs
│       │   └── response_parser.rs
│       ├── project/
│       ├── jobs/
│       ├── storage/
│       ├── validation/
│       └── export/
├── templates/
│   ├── reference_analysis.md
│   ├── creative_fusion.md
│   ├── app_ads_prompt.md
│   └── tiktok_prompt.md
├── schemas/
│   ├── reference_analysis.schema.json
│   ├── creative_dna.schema.json
│   └── muse_input.schema.json
├── tests/
├── package.json
└── README.md
```

Thư viện đề xuất: `tokio`, `serde`, `serde_json`, `rusqlite`, `sha2`, `image`, `uuid`, `tracing`, `thiserror`, thư viện JSON Schema validator tương thích. Chọn phiên bản stable và pin lockfile khi triển khai; không cần thêm dependency AI local. Dữ liệu project nằm ngoài source repository. Dùng Tauri IPC thay vì chạy HTTP server nếu không cần.

## 11. Cấu trúc output

```text
output/project_001/
├── project.json
├── app_profile.json             # hoặc tiktok_profile.json
├── references/
│   ├── ref_001/
│   │   ├── metadata.json
│   │   ├── scene_list.json
│   │   ├── frame_manifest.json
│   │   ├── contact_001.jpg
│   │   ├── frames/
│   │   └── analysis.json
│   └── ref_002/
├── creative_dna.json
├── assets/
│   ├── manifest.json
│   ├── logo.png
│   └── app_demo.mp4
├── creatives/
│   └── creative_001/
│       ├── prompt.txt
│       ├── storyboard.json
│       └── brief.md
├── muse_input.json
├── prompts.csv
└── report.json
```

CSV sử dụng UTF-8, escape newline/dấu phẩy/quote đúng chuẩn; cân nhắc chống spreadsheet formula injection. Export tên file an toàn trên Windows, không overwrite project khác. Không sao chép toàn bộ video nguồn nếu không cần; dùng manifest đường dẫn nội bộ hoặc copy asset được chọn khi đóng gói di động.

## 12. Quản lý job và phần cứng

Trạng thái job: `pending` → `preprocessing` → `awaiting_analysis` → `analyzed` → `awaiting_fusion` → `awaiting_briefs` → `validating` → `ready_to_export` → `exported`. Trạng thái phụ `failed`, `cancelled`, `needs_review`, `needs_assets`. Không chuyển trạng thái nếu đầu vào bắt buộc chưa đủ. SQLite lưu project, videos, frames, jobs, analyses, profiles, assets, creatives, settings.

| Tài nguyên | Cấu hình hiện tại | Đánh giá thiết kế |
|---|---|---|
| CPU | Intel Core i5-14400F | Đủ cho FFmpeg và pipeline |
| GPU | GTX 1660 Super 6 GB | Không cần cho inference; có thể dùng giải mã hỗ trợ phần cứng tùy codec |
| RAM | 32 GB | Đủ cho MVP |
| SSD | Chưa rõ | Nên có 20–50 GB trống tùy số lượng và độ dài video |
| Internet | Cần | ChatGPT Web và Muse |

Mặc định tối đa 2 worker FFmpeg, giới hạn thread theo worker nếu cần, xử lý file theo hàng đợi. Không tải toàn bộ video vào RAM. Cache frame theo project, có nút dọn cache an toàn, không xóa video gốc. Đây là đánh giá thiết kế, chưa benchmark trên máy thật.

## 13. Cấu hình mặc định

```yaml
project: RustCreativeAnalyzer
platform: windows
ai_provider: chatgpt_web
handoff: manual
local_models: none
python_required: false
video_generation: external_muse
preprocessing:
  sampling_fps: 1
  scene_threshold: 0.30
  contact_sheet_columns: 3
  max_parallel_workers: 2
  audio_extract: optional
app_ads:
  default_duration_sec: 15
  duration_options: [10, 15, 20, 30, 60]
  ratios: ['9:16', '16:9', '1:1']
  default_concept_count: 3
  default_output_count: 9
  default_language: en
tiktok:
  default_duration_sec: 30
  duration_options: [15, 30, 60]
  ratios: ['9:16']
  default_output_count: 4
export:
  formats: [json, csv, txt, md]
  include_assets: true
  auto_submit: false
```

Bộ duration trên là preset dự án. Nếu Muse không hỗ trợ một giá trị (ví dụ 1Muse công bố tối thiểu 15s), phải ẩn/cảnh báo lựa chọn đó theo provider; không tự sửa yêu cầu người dùng. Tổng output = số concept × số tỷ lệ đã chọn nếu bật chế độ tạo đầy đủ biến thể.

## 14. Lộ trình triển khai

### Milestone 1 — Video Core

- [ ] Setup Rust stable, Visual Studio C++ Build Tools, WebView2, Node.js/npm, Tauri, FFmpeg/FFprobe.
- [ ] Desktop UI, SQLite migration, project CRUD, profile CRUD.
- [ ] Import video, thumbnail, metadata, preview, duplicate detection.
- [ ] Frame extraction, scene detection, contact sheet, cache, job queue.

### Milestone 2 — ChatGPT Analysis

- [ ] Template A, analysis package, copy prompt, mở ChatGPT.
- [ ] Import JSON, schema validator, hiển thị timeline và evidence.
- [ ] Template B và Creative DNA, tổng hợp nhiều video, sửa lỗi riêng lẻ.

### Milestone 3 — Muse Creative Output

- [ ] Template C cho App Ads/TikTok, tạo batch brief.
- [ ] App Profile + asset manifest, kiểm tra feature/asset.
- [ ] Preview prompt/storyboard, export JSON/CSV/TXT/MD, copy, mở Muse.
- [ ] Preset 9 quảng cáo/app và 4 TikTok/ngày, tùy chỉnh số lượng.

### Milestone 4 — Test & đóng gói

- [ ] Test video ngắn/dài, dọc/ngang, VFR, không audio, video hỏng, file tên tiếng Việt.
- [ ] Test JSON thiếu trường, sai timestamp, sai ID, thiếu asset, prompt trùng, batch bị hủy.
- [ ] Test restart/resume, cache, cancel FFmpeg, lỗi upload/quota (hướng dẫn manual).
- [ ] Dùng 3–5 reference hợp lệ và một app thật để thử cả pipeline, bàn giao ít nhất một brief cho đúng Muse.
- [ ] Kiểm tra MP4 trả về thủ công: thời lượng, tỷ lệ, UI thật, logo, CTA, quyền sử dụng.
- [ ] Build installer Windows, hướng dẫn cài đặt và cấu hình.

### Sau MVP (không bắt buộc)

- [ ] OpenAI API adapter nếu cần phân tích hàng loạt không cần thao tác tay; dùng image inputs/frames phù hợp API hỗ trợ.
- [ ] Muse adapter nếu dịch vụ xác nhận giao diện chính thức và người dùng phê duyệt.
- [ ] Nhập số liệu quảng cáo/TikTok để đối chiếu hiệu quả concept; không cần train model.

## 15. Tiêu chí nghiệm thu MVP

1. Nhập được batch tối thiểu 10 video hợp lệ, không crash vì một video hỏng.
2. Tạo được metadata, scene list và contact sheet có timestamp cho mỗi video.
3. Người dùng có thể phân tích với ChatGPT Web và import JSON hợp lệ; lỗi được chỉ ra cụ thể.
4. Tạo được Creative DNA gắn reference ID và danh sách concept từ batch.
5. Với App Profile đủ asset, xuất được 9 brief (3 concept × 3 tỷ lệ), timeline khớp thời lượng, không bịa tính năng.
6. Với TikTok Profile, xuất được 4 brief khác nhau; giữ nguồn và phạm vi quyền sử dụng.
7. Copy từng prompt và export tất cả thành gói dùng được cho Muse; người dùng có thể gửi ít nhất một đơn thử bằng tay.
8. Không cần tải model AI local, không cần môi trường Python, không có tính năng render video thành phẩm.
9. Giữ kết quả khi đóng/mở app, retry từng job, có báo lỗi rõ ràng.

Đánh giá chất lượng ngữ nghĩa: kiểm tra bằng người thật trên một batch mẫu (đúng phân cảnh, hành động, phong cách, tính năng app); không coi điểm tự chấm của AI là đảm bảo hiệu quả CPI, ROAS hoặc viral. Chi phí và thời gian xử lý phụ thuộc quota ChatGPT, gói Muse, số lượng file và tốc độ dịch vụ; chưa có benchmark hoặc thử nghiệm tích hợp thực tế.

## 16. Nguồn tham khảo và điểm cần xác nhận

Nguồn kiểm tra ngày 08/12/2026:

- Google Ads Help — App campaigns specs and format requirements: https://support.google.com/google-ads/answer/17091671
- OpenAI Help — ChatGPT Image Inputs FAQ (hỗ trợ đính kèm video tùy nền tảng/tài khoản; phân tích có thể không đầy đủ): https://help.openai.com/en/articles/8400551-chatgpt-image-inputs-faq
- OpenAI Help — Uploading files and audio to ChatGPT: https://help.openai.com/en/articles/8555545-uploading-files-and-audio-to-chatgpt
- OpenAI Terms of Use (giới hạn tự động trích xuất dữ liệu/kết quả): https://openai.com/policies/terms-of-use/
- 1Muse, FAQ và kết nối agent (chỉ áp dụng nếu đúng dịch vụ người dùng sử dụng): https://1muse.app/?lang=en
- 1Muse Terms: https://1muse.app/terms

**Các điểm chưa xác nhận:** URL/phiên bản Muse cụ thể, gói dịch vụ, giới hạn asset/credit, contract API Muse và khả năng upload/phân tích video trên tài khoản ChatGPT thực tế. Không chặn triển khai MVP vì các điểm này: luôn có phương án contact sheet và xuất prompt/asset thủ công. Không cam kết end-to-end tự động hoàn toàn khi còn dùng ChatGPT Web qua thao tác người dùng.

**Kết luận:** Giữ dự án tập trung vào chất lượng phân tích và creative brief. Rust + FFmpeg + ChatGPT Web đủ cho giai đoạn đầu; Muse chịu trách nhiệm sản xuất video. Không mở rộng sang trình dựng video hay hệ thống AI local.
