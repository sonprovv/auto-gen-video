import { useEffect, useState } from "react";
import { open } from "@tauri-apps/plugin-dialog";
import { api, type AppInfo, type Settings as S } from "../api";
import { Action, Section } from "../components";

export default function Settings() {
  const [s, setS] = useState<S>({ ffmpeg_dir: "", muse_url: "" });
  const [info, setInfo] = useState<AppInfo | null>(null);

  useEffect(() => {
    api.getSettings().then(setS);
    api.appInfo().then(setInfo);
  }, []);

  return (
    <Section title="Cài đặt">
      <div className="form-col">
        <label>
          Thư mục FFmpeg (chứa ffmpeg.exe, ffprobe.exe). Để trống thì tự tìm trong tools/ffmpeg, rồi tới PATH.
          <span className="inline">
            <input value={s.ffmpeg_dir} onChange={(e) => setS({ ...s, ffmpeg_dir: e.target.value })} />
            <button
              className="btn btn-secondary"
              onClick={async () => {
                const dir = await open({ directory: true });
                if (dir) setS({ ...s, ffmpeg_dir: dir });
              }}
            >
              Chọn…
            </button>
          </span>
        </label>
        <label>
          Địa chỉ Muse bạn dùng (https://…). Phần mềm không tự đoán dịch vụ Muse nào.
          <input value={s.muse_url} placeholder="https://…" onChange={(e) => setS({ ...s, muse_url: e.target.value })} />
        </label>
      </div>
      <div className="actions">
        <Action
          kind="primary"
          onRun={async () => {
            await api.saveSettings(s);
            setInfo(await api.appInfo());
          }}
        >
          Lưu
        </Action>
      </div>
      {info && (
        <p className="muted">
          Phiên bản {info.version} · FFmpeg: {info.ffmpeg ?? <span className="issue-error">{info.ffmpeg_error}</span>}
        </p>
      )}
    </Section>
  );
}
