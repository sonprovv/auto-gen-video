import { useEffect, useState } from "react";
import { open } from "@tauri-apps/plugin-dialog";
import { api, type ProjectView, type Status } from "./api";
import { notifyError, setErrorSink } from "./components";
import Videos from "./pages/Videos";
import Analysis from "./pages/Analysis";
import Dna from "./pages/Dna";
import Briefs from "./pages/Briefs";
import Export from "./pages/Export";
import Settings from "./pages/Settings";

type Page = "videos" | "analysis" | "dna" | "briefs" | "export" | "settings";
const RECENT_KEY = "rca.recentProjects";

function recent(): string[] {
  try {
    return JSON.parse(localStorage.getItem(RECENT_KEY) ?? "[]");
  } catch {
    return [];
  }
}

function remember(path: string) {
  localStorage.setItem(RECENT_KEY, JSON.stringify([path, ...recent().filter((p) => p !== path)].slice(0, 8)));
}

const usable = (s: Status) => s === "valid" || s === "valid_with_warnings";

export default function App() {
  const [view, setView] = useState<ProjectView | null>(null);
  const [page, setPage] = useState<Page>("videos");
  const [error, setError] = useState<string | null>(null);

  const openPath = async (path: string) => {
    try {
      const v = await api.openProject(path);
      remember(v.path);
      setView(v);
      setPage(v.videos.length ? "analysis" : "videos");
    } catch (e) {
      notifyError(e);
    }
  };

  // Files change outside the app too (CLI, editing profile.json), so re-read
  // the project when switching pages and when the window regains focus.
  const go = async (next: Page) => {
    setError(null);
    if (view && next !== "settings") {
      try {
        setView(await api.refresh(view.path));
      } catch (e) {
        notifyError(e);
      }
    }
    setPage(next);
  };

  useEffect(() => {
    if (!view) return;
    const path = view.path;
    const onFocus = () => {
      api.refresh(path).then(setView).catch(notifyError);
    };
    window.addEventListener("focus", onFocus);
    return () => window.removeEventListener("focus", onFocus);
  }, [view?.path]);

  useEffect(() => {
    setErrorSink(setError);
    api
      .appInfo()
      .then((info) => {
        if (info.initial_project) return openPath(info.initial_project);
      })
      .catch(notifyError);
  }, []);

  const steps: { id: Page; label: string; done?: boolean; note?: string }[] = view
    ? [
        { id: "videos", label: "1. Video mẫu", done: view.videos.length > 0, note: `${view.videos.length}` },
        {
          id: "analysis",
          label: "2. Phân tích",
          done: view.videos.length > 0 && view.videos.every((v) => usable(v.analysis.status)),
          note: `${view.videos.filter((v) => usable(v.analysis.status)).length}/${view.videos.length}`,
        },
        { id: "dna", label: "3. Creative DNA", done: usable(view.dna.status) },
        { id: "briefs", label: "4. Asset & brief", done: usable(view.briefs.status) },
        { id: "export", label: "5. Xuất gói Muse", done: !!view.export, note: view.export ? `${view.export.creatives}` : undefined },
      ]
    : [];

  return (
    <div className="app">
      <aside className="sidebar">
        <div className="brand">Rust Creative Analyzer</div>
        {view && (
          <div className="project">
            <strong title={view.path}>{view.name}</strong>
            <span className="muted">{view.mode === "tiktok" ? "TikTok" : view.mode === "app_ads" ? "Quảng cáo app" : "Chưa có video"}</span>
            <button className="link" onClick={() => setView(null)}>Đổi project</button>
          </div>
        )}
        <nav>
          {steps.map((s) => (
            <button key={s.id} className={`nav ${page === s.id ? "nav-active" : ""}`} onClick={() => go(s.id)}>
              <span>{s.label}</span>
              <span className={s.done ? "ok" : "muted"}>{s.done ? "✓" : s.note ?? ""}</span>
            </button>
          ))}
          <button className={`nav ${page === "settings" ? "nav-active" : ""}`} onClick={() => go("settings")}>
            Cài đặt
          </button>
        </nav>
      </aside>

      <main className="content">
        {error && (
          <div className="toast" onClick={() => setError(null)}>
            <pre>{error}</pre>
            <span className="muted">bấm để đóng</span>
          </div>
        )}
        {page === "settings" ? (
          <Settings />
        ) : !view ? (
          <ProjectPicker onOpen={openPath} />
        ) : page === "videos" ? (
          <Videos view={view} onView={setView} />
        ) : page === "analysis" ? (
          <Analysis view={view} onView={setView} />
        ) : page === "dna" ? (
          <Dna view={view} onView={setView} />
        ) : page === "briefs" ? (
          <Briefs view={view} onView={setView} />
        ) : (
          <Export view={view} onView={setView} />
        )}
      </main>
    </div>
  );
}

function ProjectPicker({ onOpen }: { onOpen: (path: string) => void }) {
  const list = recent();
  return (
    <section className="card">
      <h2>Chọn project</h2>
      <p className="hint">
        Mỗi project là một thư mục: chứa gói phân tích video mẫu, các câu trả lời ChatGPT, profile, asset và gói xuất cho Muse. Chọn thư mục trống để tạo
        project mới, hoặc thư mục đã tạo bằng CLI (<code>rca preprocess -o …</code>).
      </p>
      <button
        className="btn btn-primary"
        onClick={async () => {
          const dir = await open({ directory: true });
          if (dir) onOpen(dir);
        }}
      >
        Mở hoặc tạo project…
      </button>
      {list.length > 0 && (
        <>
          <h3>Gần đây</h3>
          <ul className="recent">
            {list.map((p) => (
              <li key={p}>
                <button className="link" onClick={() => onOpen(p)}>
                  {p}
                </button>
              </li>
            ))}
          </ul>
        </>
      )}
    </section>
  );
}
