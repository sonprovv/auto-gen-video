import { useState } from "react";
import { api, type ProjectView } from "../api";
import { Action, Section, copyText } from "../components";

const STATUS_TEXT: Record<string, string> = {
  ready: "Sẵn sàng",
  needs_assets: "Thiếu asset",
  needs_review: "Cần duyệt",
};

export default function Export({ view, onView }: { view: ProjectView; onView: (v: ProjectView) => void }) {
  const [copyAssets, setCopyAssets] = useState(true);
  const briefsReady = view.briefs.status === "valid" || view.briefs.status === "valid_with_warnings";
  const s = view.export;
  return (
    <>
      <Section title="Xuất gói cho Muse">
        <p className="hint">
          Mỗi brief tách thành từng tỷ lệ. Ghi ra <code>export/</code>: muse_batch.md (một tin nhắn cho cả lô), muse_input.json, prompts.csv (mở
          được bằng Excel), prompts.txt, và mỗi creative một thư mục có prompt.txt, storyboard.json, brief.md. Phần mềm <b>không tự gửi đơn</b>: bạn
          dán vào Muse và đính kèm asset.
        </p>
        <p className="hint">
          Nhanh nhất: bấm <b>Copy cả lô cho Muse</b>, dán vào Muse thành một tin nhắn, rồi đính kèm mọi file trong <code>export/assets</code>.
        </p>
        <label className="check">
          <input type="checkbox" checked={copyAssets} onChange={(e) => setCopyAssets(e.target.checked)} /> Chép asset được dùng vào export/assets
        </label>
        <div className="actions">
          <Action kind="primary" disabled={!briefsReady} onRun={async () => onView(await api.exportPackage(view.path, copyAssets))}>
            Xuất gói
          </Action>
          {s && (
            <Action
              onRun={async () => {
                const text = await api.readText(view.path, "export/muse_batch.md");
                // Only the part addressed to Muse, after the instructions line.
                const cut = text.indexOf("\n---\n");
                await copyText(cut >= 0 ? text.slice(cut + 5).trim() : text);
              }}
            >
              Copy cả lô cho Muse
            </Action>
          )}
          {s && <Action onRun={() => api.openInExplorer(view.path, "export")}>Mở thư mục export</Action>}
          <Action onRun={() => api.openService("muse")}>Mở Muse</Action>
        </div>
        {!briefsReady && <p className="hint">Cần briefs.json hợp lệ trước.</p>}
        {s && (
          <p>
            {s.creatives} creative: <b>{s.ready}</b> sẵn sàng, <b>{s.needs_assets}</b> thiếu asset, <b>{s.needs_review}</b> cần duyệt
            {s.copied_assets > 0 && `, đã chép ${s.copied_assets} asset`}.
          </p>
        )}
        {s?.warnings.map((w) => (
          <p key={w} className="issue-warning">
            {w}
          </p>
        ))}
      </Section>
      {view.creatives.length > 0 && (
        <Section title={`Creative (${view.creatives.length})`}>
          <table className="table">
            <thead>
              <tr>
                <th>ID</th>
                <th>Tên</th>
                <th>Tỷ lệ</th>
                <th>Trạng thái</th>
                <th />
              </tr>
            </thead>
            <tbody>
              {view.creatives.map((c) => (
                <tr key={c.creative_id}>
                  <td>
                    <code>{c.creative_id}</code>
                  </td>
                  <td>{c.title}</td>
                  <td>{c.aspect_ratio}</td>
                  <td className={`st-${c.status}`}>{STATUS_TEXT[c.status] ?? c.status}</td>
                  <td className="row-actions">
                    <Action onRun={() => copyText(c.prompt)}>Copy prompt</Action>
                    <Action onRun={() => api.openInExplorer(view.path, `export/creatives/${c.creative_id}/brief.md`)}>Mở brief</Action>
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
        </Section>
      )}
    </>
  );
}
