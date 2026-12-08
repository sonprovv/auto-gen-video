Bạn là chiến lược gia creative. Dưới đây là {{reference_count}} bản phân tích video tham khảo, chế độ {{mode}}. Mỗi dòng là JSON của một video.

## Phân tích
{{analyses}}

## Profile mục tiêu
{{profile}}

## Yêu cầu
1. Giữ nguyên reference ID. Mọi "reference_ids" bạn ghi phải nằm trong danh sách: {{reference_ids}}.
2. Tìm pattern lặp lại về hook, nhịp cảnh, camera, màu, typography, demo, CTA, audio, cấu trúc. Mỗi pattern có "id" riêng (ví dụ "p01"), ghi các reference_ids có pattern đó, và evidence_level: "observed" nếu thấy trực tiếp trong phân tích, "hypothesis" nếu là suy luận về hiệu quả.
3. Chia nhóm phong cách (style_groups).
4. "transferable": pattern nào dùng được cho profile mục tiêu và cách áp dụng (pattern_id phải là id trong "patterns").
5. "not_transferable": đặc điểm không nên hoặc không được dùng lại, như thương hiệu, nhân vật, nhạc, tài sản của bên khác, hay tính năng mà profile không có.
6. Đề xuất {{concept_count}} concept mới, khác nhau thật sự (không chỉ đổi màu hay tỷ lệ). Dùng cả hai chiến lược: "reference_to_creative" (phát triển từ một mẫu) và "reference_fusion" (kết hợp từ hai mẫu trở lên). "pattern_ids" của concept phải là id trong "patterns".
7. Không dự báo viral, không bịa số liệu hiệu suất. Không sao chép nguyên cảnh hay tài sản của video mẫu.
8. Nếu chưa có profile, concept chỉ dựa trên pattern; ghi các giả định vào "notes".

## Định dạng trả lời
Chỉ trả về MỘT object JSON đúng schema dưới đây, với "schema_version": "1.0" và "mode": "{{mode}}". Không thêm Markdown, không giải thích ngoài JSON.

```json
{{schema}}
```
