import { useState } from "react";
import { convertFileSrc } from "@tauri-apps/api/core";
import { api, relative, type ProjectView, type VideoView } from "../api";
import { Action, Badge, Issues, PasteBox, Section, copyText } from "../components";

export default function Analysis({ view, onView }: { view: ProjectView; onView: (v: ProjectView) => void }) {
  const done = view.videos.filter((v) => v.analysis.status === "valid" || v.analysis.status === "valid_with_warnings").length;
  if (!view.videos.length) {
    return (
      <Section title="Phân tích bằng ChatGPT">
        <p className="hint">Thêm và xử lý video mẫu trước.</p>
      </Section>
    );
  }
  return (
    <>
      <Section title={`Phân tích bằng ChatGPT: ${done}/${view.videos.length} hợp lệ`}>
        <ol className="steps">
          <li>Bấm <b>Copy prompt</b>, mở ChatGPT, dán prompt và đính kèm các contact sheet (nút <b>Mở thư mục</b>). Nếu tài khoản cho phép thì gửi luôn video gốc.</li>
          <li>Copy toàn bộ câu trả lời của ChatGPT, dán vào ô bên dưới rồi bấm <b>Lưu và kiểm tra</b>. Có ```json hay chữ thừa cũng không sao.</li>
          <li>Nếu báo lỗi: bấm <b>Copy prompt sửa lỗi</b>, gửi lại ChatGPT trong cùng cuộc trò chuyện, rồi dán câu trả lời mới.</li>
        </ol>
      </Section>
      {view.videos.map((v) => (
        <VideoCard key={v.video_id} video={v} view={view} onView={onView} />
      ))}
    </>
  );
}

function VideoCard({ video: v, view, onView }: { video: VideoView; view: ProjectView; onView: (v: ProjectView) => void }) {
  const [zoom, setZoom] = useState<string | null>(null);
  const dir = relative(view.path, v.dir);
  return (
    <Section title={v.video_id} aside={<Badge status={v.analysis.status} />}>
      <p className="muted">{v.source_path}</p>
      <div className="sheets">
        {v.contact_sheets.map((s) => (
          <img key={s} src={convertFileSrc(s)} alt="contact sheet" onClick={() => setZoom(s)} />
        ))}
      </div>
      {zoom && (
        <div className="zoom" onClick={() => setZoom(null)}>
          <img src={convertFileSrc(zoom)} alt="contact sheet" />
        </div>
      )}
      <div className="actions">
        <Action kind="primary" onRun={async () => copyText(await api.readText(view.path, `${dir}/prompt.md`))}>
          Copy prompt
        </Action>
        <Action onRun={() => api.openService("chatgpt")}>Mở ChatGPT</Action>
        <Action onRun={() => api.openInExplorer(view.path, dir)}>Mở thư mục (contact sheet)</Action>
        {v.analysis.fix_prompt && (
          <Action onRun={async () => copyText(await api.readText(view.path, `${dir}/${v.analysis.fix_prompt}`))}>
            Copy prompt sửa lỗi
          </Action>
        )}
      </div>
      <Issues report={v.analysis} />
      {v.analysis.normalized && <p className="hint">Đã chuẩn hoá câu trả lời thành analysis.json; bản gốc lưu ở analysis.raw.txt.</p>}
      <PasteBox
        placeholder={v.analysis.status === "missing" ? "Dán câu trả lời của ChatGPT…" : "Dán câu trả lời mới để thay bản hiện tại…"}
        onSave={async (text) => onView(await api.saveAnswer(view.path, `analysis:${v.video_id}`, text))}
      />
    </Section>
  );
}
