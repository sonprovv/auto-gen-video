import { useState, type ReactNode } from "react";
import type { CheckReport, Status } from "./api";

const STATUS_TEXT: Record<Status, string> = {
  missing: "Chưa có",
  valid: "Hợp lệ",
  valid_with_warnings: "Hợp lệ, có cảnh báo",
  invalid: "Lỗi",
};

export function Badge({ status }: { status: Status }) {
  return <span className={`badge badge-${status}`}>{STATUS_TEXT[status]}</span>;
}

export function Issues({ report }: { report: CheckReport }) {
  if (!report.errors.length && !report.warnings.length) return null;
  return (
    <ul className="issues">
      {report.errors.map((e, i) => (
        <li key={`e${i}`} className="issue-error">
          <code>{e.path}</code> {e.message}
        </li>
      ))}
      {report.warnings.map((w, i) => (
        <li key={`w${i}`} className="issue-warning">
          <code>{w.path}</code> {w.message}
        </li>
      ))}
    </ul>
  );
}

/** Button that runs an async action, shows it is busy and reports errors. */
export function Action({
  onRun,
  children,
  kind = "secondary",
  disabled,
  title,
}: {
  onRun: () => Promise<unknown>;
  children: ReactNode;
  kind?: "primary" | "secondary";
  disabled?: boolean;
  title?: string;
}) {
  const [busy, setBusy] = useState(false);
  const [done, setDone] = useState(false);
  return (
    <button
      className={`btn btn-${kind}`}
      disabled={disabled || busy}
      title={title}
      onClick={async () => {
        setBusy(true);
        try {
          await onRun();
          setDone(true);
          setTimeout(() => setDone(false), 1200);
        } catch (e) {
          notifyError(e);
        } finally {
          setBusy(false);
        }
      }}
    >
      {busy ? "Đang chạy…" : done ? "✓ Xong" : children}
    </button>
  );
}

let errorSink: ((msg: string) => void) | null = null;
export function setErrorSink(fn: (msg: string) => void) {
  errorSink = fn;
}
export function notifyError(e: unknown) {
  const msg = typeof e === "string" ? e : e instanceof Error ? e.message : JSON.stringify(e);
  errorSink?.(msg);
}

export async function copyText(text: string) {
  await navigator.clipboard.writeText(text);
}

/** Text box for a ChatGPT answer plus the button that saves and checks it. */
export function PasteBox({
  onSave,
  placeholder,
}: {
  onSave: (text: string) => Promise<unknown>;
  placeholder: string;
}) {
  const [text, setText] = useState("");
  return (
    <div className="paste">
      <textarea value={text} onChange={(e) => setText(e.target.value)} placeholder={placeholder} rows={5} />
      <Action
        kind="primary"
        disabled={!text.trim()}
        onRun={async () => {
          await onSave(text);
          setText("");
        }}
      >
        Lưu và kiểm tra
      </Action>
    </div>
  );
}

export function Section({ title, children, aside }: { title: string; children: ReactNode; aside?: ReactNode }) {
  return (
    <section className="card">
      <header className="card-head">
        <h2>{title}</h2>
        {aside}
      </header>
      {children}
    </section>
  );
}

export function seconds(s: number) {
  return Number.isInteger(s) ? `${s}s` : `${s.toFixed(1)}s`;
}
