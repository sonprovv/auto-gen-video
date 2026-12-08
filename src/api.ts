import { invoke } from "@tauri-apps/api/core";

export type Mode = "app_ads" | "tiktok";
export type Status = "missing" | "valid" | "valid_with_warnings" | "invalid";

export type Issue = { path: string; message: string };

export type CheckReport = {
  document: string;
  subject: string;
  status: Status;
  errors: Issue[];
  warnings: Issue[];
  normalized: boolean;
  fix_prompt: string | null;
  checked_unix: number;
};

export type VideoView = {
  video_id: string;
  dir: string;
  source_path: string;
  duration_sec: number;
  scenes: number;
  frames: number;
  contact_sheets: string[];
  warnings: string[];
  analysis: CheckReport;
};

export type AssetKind = "logo" | "screenshot" | "screen_recording" | "image" | "video" | "audio" | "other";

export type Asset = {
  asset_id: string;
  kind: AssetKind;
  file: string;
  sha256: string;
  size_bytes: number;
  description: string;
};

export type DnaRequest = { mode: Mode; reference_ids: string[]; concept_count: number; profile: string | null };

export type BriefsRequest = {
  mode: Mode;
  duration_sec: number;
  language: string;
  ratios: string[];
  concept_ids: string[];
  profile: string;
  profile_has_pricing: boolean;
};

export type ExportSummary = {
  dir: string;
  creatives: number;
  ready: number;
  needs_assets: number;
  needs_review: number;
  copied_assets: number;
  warnings: string[];
};

export type Concept = {
  concept_id: string;
  title: string;
  strategy: string;
  reference_ids: string[];
  hook: string;
  description: string;
};

export type CreativeView = {
  creative_id: string;
  title: string;
  aspect_ratio: string;
  status: string;
  prompt: string;
};

export type ProjectView = {
  path: string;
  name: string;
  mode: Mode | null;
  videos: VideoView[];
  dna: CheckReport;
  briefs: CheckReport;
  has_dna_prompt: boolean;
  has_briefs_prompt: boolean;
  dna_request: DnaRequest | null;
  briefs_request: BriefsRequest | null;
  profile: { path: string; exists: boolean; error: string | null };
  assets: { assets: Asset[] };
  concepts: Concept[];
  export: ExportSummary | null;
  creatives: CreativeView[];
};

export type VideoReport = {
  source: string;
  status: "processed" | "cached" | "duplicate" | "failed";
  video_id: string | null;
  duplicate_of: string | null;
  error: string | null;
  scenes: number;
  frames: number;
};

export type BatchReport = {
  total: number;
  processed: number;
  cached: number;
  duplicates: number;
  failed: number;
  videos: VideoReport[];
};

export type ProgressEvent = {
  kind: "started" | "stage" | "finished";
  video_id: string | null;
  source: string | null;
  stage: string | null;
  status: string | null;
  error: string | null;
};

export type Settings = { ffmpeg_dir: string; muse_url: string };
export type AppInfo = {
  version: string;
  ffmpeg: string | null;
  ffmpeg_error: string | null;
  initial_project: string | null;
};

export type PreprocessArgs = {
  project: string;
  inputs: string[];
  mode: Mode;
  scene_threshold: number;
  fps: number;
  max_frames: number;
  cols: number;
  rows: number;
  workers: number;
  audio: boolean;
  force: boolean;
};

export const api = {
  appInfo: () => invoke<AppInfo>("app_info"),
  getSettings: () => invoke<Settings>("get_settings"),
  saveSettings: (settings: Settings) => invoke<void>("save_settings", { settings }),
  openProject: (path: string) => invoke<ProjectView>("open_project", { path }),
  refresh: (project: string) => invoke<ProjectView>("refresh_project", { project }),
  preprocess: (args: PreprocessArgs) => invoke<BatchReport>("preprocess", { args }),
  cancelPreprocess: () => invoke<void>("cancel_preprocess"),
  readText: (project: string, rel: string) => invoke<string>("read_project_text", { project, rel }),
  saveAnswer: (project: string, target: string, text: string) =>
    invoke<ProjectView>("save_answer", { project, target, text }),
  makeDnaPrompt: (project: string, concepts: number | null) =>
    invoke<ProjectView>("make_dna_prompt", { project, concepts }),
  setProfile: (project: string, mode: Mode, from: string | null) =>
    invoke<ProjectView>("set_profile", { project, mode, from }),
  addAssets: (project: string, dir: string) => invoke<ProjectView>("add_assets", { project, dir }),
  updateAsset: (project: string, assetId: string, kind: AssetKind, description: string) =>
    invoke<ProjectView>("update_asset", { project, assetId, kind, description }),
  makeBriefsPrompt: (args: {
    project: string;
    duration_sec: number | null;
    ratios: string[] | null;
    language: string | null;
    concept_ids: string[] | null;
  }) => invoke<{ view: ProjectView; warnings: string[] }>("make_briefs_prompt", { args }),
  exportPackage: (project: string, copyAssets: boolean) =>
    invoke<ProjectView>("export_package", { project, copyAssets }),
  openInExplorer: (project: string, rel: string) => invoke<void>("open_in_explorer", { project, rel }),
  openService: (service: "chatgpt" | "muse") => invoke<void>("open_service", { service }),
};

/** Path of a file inside the project, relative to its root, with `/`. */
export function relative(project: string, abs: string): string {
  const norm = (p: string) => p.replace(/\\/g, "/").replace(/\/+$/, "");
  const root = norm(project);
  const full = norm(abs);
  return full.toLowerCase().startsWith(root.toLowerCase() + "/") ? full.slice(root.length + 1) : full;
}
