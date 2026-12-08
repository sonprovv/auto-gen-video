import { useState } from "react";
import { open } from "@tauri-apps/plugin-dialog";
import { api, type ProjectView } from "../api";
import { Action, Badge, Issues, PasteBox, Section, copyText } from "../components";

export function ProfileBox({ view, onView }: { view: ProjectView; onView: (v: ProjectView) => void }) {
  const mode = view.mode;
  const p = view.profile;
  return (
    <Section title={mode === "tiktok" ? "TikTok Profile" : "App Profile"}>
      <p className="hint">
        Thông tin thật về {mode === "tiktok" ? "kênh" : "app"}, lưu ở <code>profile.json</code> trong project. Chỉ ghi tính năng đã
        xác minh vào <code>verified_features</code>; chỉ điền <code>pricing</code> khi giá đã chắc chắn.
      </p>
      {!mode && <p className="issue-warning">Chưa xác định chế độ: xử lý video mẫu trước.</p>}
      {p.exists ? (
        p.error ? <pre className="issue-error pre">{p.error}</pre> : <p className="ok">✓ Profile hợp lệ</p>
      ) : (
        <p className="muted">Chưa có profile.</p>
      )}
      <div className="actions">
        {!p.exists && (
          <Action kind="primary" disabled={!mode} onRun={async () => onView(await api.setProfile(view.path, mode!, null))}>
            Tạo từ mẫu
          </Action>
        )}
        <Action
          disabled={!mode}
          onRun={async () => {
            const src = await open({ filters: [{ name: "JSON", extensions: ["json"] }] });
            if (src) onView(await api.setProfile(view.path, mode!, src));
          }}
        >
          Nhập file JSON…
        </Action>
        {p.exists && <Action onRun={() => api.openInExplorer(view.path, "profile.json")}>Mở để sửa</Action>}
        {p.exists && <Action onRun={async () => onView(await api.refresh(view.path))}>Kiểm tra lại</Action>}
      </div>
    </Section>
  );
}

export default function Dna({ view, onView }: { view: ProjectView; onView: (v: ProjectView) => void }) {
  const valid = view.videos.filter((v) => v.analysis.status === "valid" || v.analysis.status === "valid_with_warnings");
  const defaultCount = view.mode === "tiktok" ? 4 : 3;
  const [count, setCount] = useState(view.dna_request?.concept_count ?? defaultCount);
  const fix = view.dna.fix_prompt;

  return (
    <>
      <ProfileBox view={view} onView={onView} />
      <Section title="Creative DNA" aside={<Badge status={view.dna.status} />}>
        <p className="hint">
          Gộp {valid.length}/{view.videos.length} bản phân tích hợp lệ thành pattern và concept mới. Video chưa có phân tích hợp lệ sẽ bị bỏ qua.
          {!view.profile.exists && " Chưa có profile thì concept chỉ dựa trên pattern."}
        </p>
        <div className="form-row">
          <label>
            Số concept
            <input type="number" min={1} max={20} value={count} onChange={(e) => setCount(+e.target.value)} />
          </label>
        </div>
        <div className="actions">
          <Action
            kind="primary"
            disabled={!valid.length}
            onRun={async () => {
              const v = await api.makeDnaPrompt(view.path, count);
              onView(v);
              await copyText(await api.readText(view.path, "dna_prompt.md"));
            }}
          >
            Tạo và copy prompt
          </Action>
          {view.has_dna_prompt && (
            <Action onRun={async () => copyText(await api.readText(view.path, "dna_prompt.md"))}>Copy lại prompt</Action>
          )}
          <Action onRun={() => api.openService("chatgpt")}>Mở ChatGPT</Action>
          {fix && <Action onRun={async () => copyText(await api.readText(view.path, fix))}>Copy prompt sửa lỗi</Action>}
        </div>
        {view.dna_request && (
          <p className="muted">
            Prompt gần nhất: {view.dna_request.reference_ids.length} video, {view.dna_request.concept_count} concept.
          </p>
        )}
        <Issues report={view.dna} />
        <PasteBox
          placeholder="Dán Creative DNA (JSON) mà ChatGPT trả về…"
          onSave={async (text) => onView(await api.saveAnswer(view.path, "dna", text))}
        />
      </Section>
      {view.concepts.length > 0 && (
        <Section title={`Concept (${view.concepts.length})`}>
          <div className="grid">
            {view.concepts.map((c) => (
              <article key={c.concept_id} className="concept">
                <strong>
                  {c.concept_id} · {c.title}
                </strong>
                <span className="muted">
                  {c.strategy === "reference_fusion" ? "Kết hợp nhiều mẫu" : "Phát triển từ một mẫu"} · {c.reference_ids.join(", ")}
                </span>
                <span>
                  <b>Hook:</b> {c.hook}
                </span>
                <span>{c.description}</span>
              </article>
            ))}
          </div>
        </Section>
      )}
    </>
  );
}
