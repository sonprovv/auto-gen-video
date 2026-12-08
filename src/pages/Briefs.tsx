import { useState } from "react";
import { open } from "@tauri-apps/plugin-dialog";
import { api, type AssetKind, type ProjectView } from "../api";
import { Action, Badge, Issues, PasteBox, Section, copyText, notifyError } from "../components";
import { ProfileBox } from "./Dna";

const KINDS: [AssetKind, string][] = [
  ["logo", "Logo"],
  ["screenshot", "Screenshot app"],
  ["screen_recording", "Quay màn hình app"],
  ["image", "Ảnh khác"],
  ["video", "Video khác"],
  ["audio", "Audio"],
  ["other", "Khác"],
];
const ALL_RATIOS = ["9:16", "16:9", "1:1", "4:5"];

export default function Briefs({ view, onView }: { view: ProjectView; onView: (v: ProjectView) => void }) {
  const tiktok = view.mode === "tiktok";
  const req = view.briefs_request;
  const [duration, setDuration] = useState(req?.duration_sec ?? (tiktok ? 30 : 15));
  const [ratios, setRatios] = useState<string[]>(req?.ratios ?? (tiktok ? ["9:16"] : ["9:16", "16:9", "1:1"]));
  const [language, setLanguage] = useState(req?.language ?? "");
  // null = not touched yet: follow the last request, else every concept.
  const [picked, setConcepts] = useState<string[] | null>(null);
  const known = view.concepts.map((c) => c.concept_id);
  const concepts = (picked ?? req?.concept_ids ?? known).filter((id) => known.includes(id));
  const [warnings, setWarnings] = useState<string[]>([]);
  const dnaReady = view.dna.status === "valid" || view.dna.status === "valid_with_warnings";
  const fix = view.briefs.fix_prompt;

  const toggle = (list: string[], item: string) => (list.includes(item) ? list.filter((x) => x !== item) : [...list, item]);

  return (
    <>
      <Section
        title={`Asset thật (${view.assets.assets.length})`}
        aside={
          <Action
            onRun={async () => {
              const dir = await open({ directory: true });
              if (dir) onView(await api.addAssets(view.path, dir));
            }}
          >
            Thêm thư mục asset…
          </Action>
        }
      >
        <p className="hint">
          Logo, screenshot, video quay màn hình app thật. ChatGPT chỉ biết asset qua <b>mô tả</b>, nên hãy ghi rõ (ví dụ "quay màn hình chọn màu viền").
          Phần demo trong brief bắt buộc dùng screenshot hoặc quay màn hình thật.
        </p>
        {view.assets.assets.length > 0 && (
          <table className="table">
            <thead>
              <tr>
                <th>ID</th>
                <th>Loại</th>
                <th>Mô tả</th>
                <th>File</th>
              </tr>
            </thead>
            <tbody>
              {view.assets.assets.map((a) => (
                <tr key={a.asset_id}>
                  <td>
                    <code>{a.asset_id}</code>
                  </td>
                  <td>
                    <select
                      value={a.kind}
                      onChange={async (e) => {
                        try {
                          onView(await api.updateAsset(view.path, a.asset_id, e.target.value as AssetKind, a.description));
                        } catch (err) {
                          notifyError(err);
                        }
                      }}
                    >
                      {KINDS.map(([k, label]) => (
                        <option key={k} value={k}>
                          {label}
                        </option>
                      ))}
                    </select>
                  </td>
                  <td>
                    <input
                      defaultValue={a.description}
                      placeholder="Mô tả asset…"
                      onBlur={async (e) => {
                        if (e.target.value === a.description) return;
                        try {
                          onView(await api.updateAsset(view.path, a.asset_id, a.kind, e.target.value));
                        } catch (err) {
                          notifyError(err);
                        }
                      }}
                    />
                  </td>
                  <td className="muted" title={a.file}>
                    {a.file.split(/[\\/]/).pop()}
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
        )}
      </Section>

      <ProfileBox view={view} onView={onView} />

      <Section title="Brief cho Muse" aside={<Badge status={view.briefs.status} />}>
        {!dnaReady ? (
          <p className="hint">Cần Creative DNA hợp lệ trước.</p>
        ) : (
          <>
            <div className="form-row">
              <label>
                Thời lượng (giây)
                <input type="number" min={5} max={600} value={duration} onChange={(e) => setDuration(+e.target.value)} />
              </label>
              <label>
                Ngôn ngữ chữ/voice
                <input value={language} placeholder="theo profile" onChange={(e) => setLanguage(e.target.value)} />
              </label>
              <fieldset>
                <legend>Tỷ lệ</legend>
                {ALL_RATIOS.map((r) => (
                  <label key={r} className="check">
                    <input type="checkbox" checked={ratios.includes(r)} onChange={() => setRatios(toggle(ratios, r))} /> {r}
                  </label>
                ))}
              </fieldset>
            </div>
            <fieldset>
              <legend>Concept</legend>
              {view.concepts.map((c) => (
                <label key={c.concept_id} className="check">
                  <input
                    type="checkbox"
                    checked={concepts.includes(c.concept_id)}
                    onChange={() => setConcepts(toggle(concepts, c.concept_id))}
                  />{" "}
                  {c.concept_id} · {c.title}
                </label>
              ))}
            </fieldset>
            <p className="muted">
              Sẽ ra {concepts.length} concept × {ratios.length} tỷ lệ = <b>{concepts.length * ratios.length} video</b>.
            </p>
            <div className="actions">
              <Action
                kind="primary"
                disabled={!view.profile.exists || !concepts.length || !ratios.length}
                title={!view.profile.exists ? "Cần profile" : undefined}
                onRun={async () => {
                  const r = await api.makeBriefsPrompt({
                    project: view.path,
                    duration_sec: duration,
                    ratios,
                    language: language.trim() || null,
                    concept_ids: concepts,
                  });
                  setWarnings(r.warnings);
                  onView(r.view);
                  await copyText(await api.readText(view.path, "briefs_prompt.md"));
                }}
              >
                Tạo và copy prompt
              </Action>
              {view.has_briefs_prompt && (
                <Action onRun={async () => copyText(await api.readText(view.path, "briefs_prompt.md"))}>Copy lại prompt</Action>
              )}
              <Action onRun={() => api.openService("chatgpt")}>Mở ChatGPT</Action>
              {fix && <Action onRun={async () => copyText(await api.readText(view.path, fix))}>Copy prompt sửa lỗi</Action>}
            </div>
            {warnings.map((w) => (
              <p key={w} className="issue-warning">
                {w}
              </p>
            ))}
            <Issues report={view.briefs} />
            <PasteBox
              placeholder="Dán briefs (JSON) mà ChatGPT trả về…"
              onSave={async (text) => onView(await api.saveAnswer(view.path, "briefs", text))}
            />
          </>
        )}
      </Section>
    </>
  );
}
