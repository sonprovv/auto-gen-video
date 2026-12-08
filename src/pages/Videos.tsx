import { useEffect, useState } from "react";
import { convertFileSrc } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import { open } from "@tauri-apps/plugin-dialog";
import { api, relative, type BatchReport, type Mode, type ProgressEvent, type ProjectView } from "../api";
import { Action, Section, notifyError, seconds } from "../components";

const VIDEO_EXT = ["mp4", "mov", "mkv", "webm", "m4v"];
const STAGE_TEXT: Record<string, string> = {
  probe: "đọc metadata",
  scenes: "tìm chuyển cảnh",
  frames: "trích frame",
  contact_sheets: "làm contact sheet",
  audio: "tách audio",
};
const STATUS_TEXT: Record<string, string> = {
  processed: "xong",
  cached: "lấy từ cache",
  duplicate: "trùng, bỏ qua",
  failed: "lỗi",
};

export default function Videos({ view, onView }: { view: ProjectView; onView: (v: ProjectView) => void }) {
  const [inputs, setInputs] = useState<string[]>([]);
  const [mode, setMode] = useState<Mode>(view.mode ?? "app_ads");
  const [threshold, setThreshold] = useState(0.3);
  const [fps, setFps] = useState(1);
  const [maxFrames, setMaxFrames] = useState(48);
  const [audio, setAudio] = useState(false);
  const [force, setForce] = useState(false);
  const [running, setRunning] = useState(false);
  const [log, setLog] = useState<string[]>([]);
  const [report, setReport] = useState<BatchReport | null>(null);
  const [hover, setHover] = useState(false);

  useEffect(() => {
    const add = (paths: string[]) => setInputs((old) => [...new Set([...old, ...paths])]);
    const un = getCurrentWebview().onDragDropEvent((e) => {
      if (e.payload.type === "over" || e.payload.type === "enter") setHover(true);
      else if (e.payload.type === "drop") {
        setHover(false);
        add(e.payload.paths);
      } else setHover(false);
    });
    return () => {
      un.then((f) => f());
    };
  }, []);

  useEffect(() => {
    const un = listen<ProgressEvent>("preprocess-progress", ({ payload: p }) => {
      const line =
        p.kind === "started"
          ? `[${p.video_id}] bắt đầu: ${p.source}`
          : p.kind === "stage"
            ? `[${p.video_id}] ${STAGE_TEXT[p.stage ?? ""] ?? p.stage}`
            : `[${p.video_id ?? "?"}] ${STATUS_TEXT[p.status ?? ""] ?? p.status}${p.error ? `: ${p.error}` : ""}`;
      setLog((old) => [...old.slice(-300), line]);
    });
    return () => {
      un.then((f) => f());
    };
  }, []);

  const pickFiles = async () => {
    const picked = await open({ multiple: true, filters: [{ name: "Video", extensions: VIDEO_EXT }] });
    if (picked) setInputs((old) => [...new Set([...old, ...picked])]);
  };
  const pickFolder = async () => {
    const picked = await open({ directory: true });
    if (picked) setInputs((old) => [...new Set([...old, picked])]);
  };

  const run = async () => {
    setRunning(true);
    setLog([]);
    setReport(null);
    try {
      const r = await api.preprocess({
        project: view.path,
        inputs,
        mode,
        scene_threshold: threshold,
        fps,
        max_frames: maxFrames,
        cols: 3,
        rows: 3,
        workers: 2,
        audio,
        force,
      });
      setReport(r);
      setInputs([]);
      onView(await api.refresh(view.path));
    } catch (e) {
      notifyError(e);
    } finally {
      setRunning(false);
    }
  };

  const modeLocked = view.videos.length > 0;
  return (
    <>
      <Section title="Thêm video mẫu">
        <div className={`drop ${hover ? "drop-hover" : ""}`}>
          Kéo thả file video hoặc thư mục vào cửa sổ, hoặc
          <button className="btn btn-secondary" onClick={pickFiles}>Chọn file</button>
          <button className="btn btn-secondary" onClick={pickFolder}>Chọn thư mục</button>
        </div>
        {inputs.length > 0 && (
          <ul className="inputs">
            {inputs.map((p) => (
              <li key={p}>
                {p}
                <button className="link" onClick={() => setInputs(inputs.filter((x) => x !== p))}>bỏ</button>
              </li>
            ))}
          </ul>
        )}
        <div className="form-row">
          <label>
            Chế độ
            <select value={mode} disabled={modeLocked} onChange={(e) => setMode(e.target.value as Mode)}>
              <option value="app_ads">Quảng cáo app (Google Ads)</option>
              <option value="tiktok">TikTok</option>
            </select>
          </label>
          <label>
            Ngưỡng chuyển cảnh
            <input type="number" min={0.05} max={0.95} step={0.05} value={threshold} onChange={(e) => setThreshold(+e.target.value)} />
          </label>
          <label>
            Frame/giây
            <input type="number" min={0.2} max={10} step={0.5} value={fps} onChange={(e) => setFps(+e.target.value)} />
          </label>
          <label>
            Tối đa frame
            <input type="number" min={6} max={500} value={maxFrames} onChange={(e) => setMaxFrames(+e.target.value)} />
          </label>
          <label className="check">
            <input type="checkbox" checked={audio} onChange={(e) => setAudio(e.target.checked)} /> Tách audio
          </label>
          <label className="check">
            <input type="checkbox" checked={force} onChange={(e) => setForce(e.target.checked)} /> Bỏ cache
          </label>
        </div>
        {modeLocked && <p className="hint">Project đã có video ở chế độ {view.mode}; video mới dùng cùng chế độ.</p>}
        <div className="actions">
          <button className="btn btn-primary" disabled={!inputs.length || running} onClick={run}>
            {running ? "Đang xử lý…" : inputs.length ? `Xử lý ${inputs.length} mục` : "Xử lý"}
          </button>
          {running && (
            <button className="btn btn-secondary" onClick={() => api.cancelPreprocess()}>Hủy</button>
          )}
        </div>
        {log.length > 0 && <pre className="log">{log.join("\n")}</pre>}
        {report && (
          <p className="hint">
            Tổng {report.total}: {report.processed} xử lý, {report.cached} cache, {report.duplicates} trùng, {report.failed} lỗi.
          </p>
        )}
      </Section>

      <Section title={`Video đã xử lý (${view.videos.length})`}>
        {view.videos.length === 0 ? (
          <p className="hint">Chưa có video nào.</p>
        ) : (
          <div className="grid">
            {view.videos.map((v) => (
              <article key={v.video_id} className="video">
                {v.contact_sheets[0] && <img src={convertFileSrc(v.contact_sheets[0])} alt={v.video_id} />}
                <div className="video-body">
                  <strong>{v.video_id}</strong>
                  <span className="muted" title={v.source_path}>{v.source_path.split(/[\\/]/).pop()}</span>
                  <span>
                    {seconds(v.duration_sec)} · {v.scenes} cảnh · {v.frames} frame · {v.contact_sheets.length} sheet
                  </span>
                  {v.warnings.map((w) => (
                    <span key={w} className="issue-warning">{w}</span>
                  ))}
                  <Action onRun={() => api.openInExplorer(view.path, relative(view.path, v.dir))}>Mở thư mục</Action>
                </div>
              </article>
            ))}
          </div>
        )}
      </Section>
    </>
  );
}
