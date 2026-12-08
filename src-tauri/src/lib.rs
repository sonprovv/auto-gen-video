//! Tauri shell around `rca-core`. Heavy steps run on blocking threads so the
//! window stays responsive; file access is limited to the open project.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use rca_core::analysis::load_packages;
use rca_core::assets::{load_manifest, manifest_path, scan_assets, AssetKind, AssetManifest};
use rca_core::briefs::{build_briefs_prompt, BriefsOptions, BriefsRequest};
use rca_core::check::{check_document, CheckReport, CheckSpec, Findings};
use rca_core::contact_sheet::SheetConfig;
use rca_core::dna::{build_dna_prompt, DnaRequest};
use rca_core::export::{export, ExportSummary};
use rca_core::ffmpeg::FfmpegTools;
use rca_core::preprocess::{
    collect_inputs, read_json, run_batch, write_json, BatchReport, PreprocessOptions, Progress,
};
use rca_core::profile::{example_profile, load_profile};
use rca_core::project::{check_project, ProjectCheck};
use rca_core::sampler::SamplingConfig;
use rca_core::Mode;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tauri::{AppHandle, Emitter, Manager, State};
use tauri_plugin_opener::OpenerExt;

type CmdResult<T> = Result<T, String>;

fn err(e: impl std::fmt::Display) -> String {
    e.to_string()
}

/// Runs blocking work off the UI thread.
async fn blocking<T: Send + 'static>(
    f: impl FnOnce() -> CmdResult<T> + Send + 'static,
) -> CmdResult<T> {
    tauri::async_runtime::spawn_blocking(f).await.map_err(err)?
}

/// Resolves `rel` inside `project`, refusing anything that escapes it.
fn inside(project: &Path, rel: &str) -> CmdResult<PathBuf> {
    let root = fs::canonicalize(project).map_err(err)?;
    let target = fs::canonicalize(root.join(rel)).map_err(err)?;
    if target.starts_with(&root) {
        Ok(target)
    } else {
        Err(format!("{rel} nằm ngoài thư mục project"))
    }
}

// ---------------------------------------------------------------- settings

#[derive(Serialize, Deserialize, Clone, Default)]
struct Settings {
    /// Folder with ffmpeg.exe / ffprobe.exe; empty means auto-detect.
    #[serde(default)]
    ffmpeg_dir: String,
    /// Address of the Muse service the user works with; not assumed.
    #[serde(default)]
    muse_url: String,
}

fn settings_path(app: &AppHandle) -> CmdResult<PathBuf> {
    Ok(app
        .path()
        .app_config_dir()
        .map_err(err)?
        .join("settings.json"))
}

fn load_settings(app: &AppHandle) -> Settings {
    settings_path(app)
        .ok()
        .and_then(|p| read_json(&p).ok())
        .unwrap_or_default()
}

#[tauri::command]
fn get_settings(app: AppHandle) -> Settings {
    load_settings(&app)
}

#[tauri::command]
fn save_settings(app: AppHandle, settings: Settings) -> CmdResult<()> {
    let path = settings_path(&app)?;
    fs::create_dir_all(path.parent().unwrap()).map_err(err)?;
    write_json(&path, &settings).map_err(err)
}

fn tools(app: &AppHandle) -> CmdResult<FfmpegTools> {
    let s = load_settings(app);
    let dir = (!s.ffmpeg_dir.trim().is_empty()).then(|| PathBuf::from(s.ffmpeg_dir.trim()));
    FfmpegTools::locate(dir.as_deref()).map_err(err)
}

#[derive(Serialize)]
struct AppInfo {
    version: &'static str,
    ffmpeg: Option<String>,
    ffmpeg_error: Option<String>,
    /// Folder given on the command line (`rca-desktop <project>`), opened at start.
    initial_project: Option<String>,
}

#[tauri::command]
fn app_info(app: AppHandle) -> AppInfo {
    let (ffmpeg, ffmpeg_error) = match tools(&app) {
        Ok(t) => (Some(t.ffmpeg.display().to_string()), None),
        Err(e) => (None, Some(e)),
    };
    AppInfo {
        version: env!("CARGO_PKG_VERSION"),
        ffmpeg,
        ffmpeg_error,
        initial_project: std::env::args_os()
            .nth(1)
            .map(PathBuf::from)
            .filter(|p| p.is_dir())
            .map(|p| p.display().to_string()),
    }
}

// ----------------------------------------------------------------- project

#[derive(Serialize)]
struct VideoView {
    video_id: String,
    dir: String,
    source_path: String,
    duration_sec: f64,
    scenes: usize,
    frames: usize,
    contact_sheets: Vec<String>,
    warnings: Vec<String>,
    analysis: CheckReport,
}

#[derive(Serialize, Deserialize)]
struct CreativeView {
    creative_id: String,
    title: String,
    aspect_ratio: String,
    status: String,
    prompt: String,
}

#[derive(Serialize)]
struct ProjectView {
    path: String,
    name: String,
    mode: Option<Mode>,
    videos: Vec<VideoView>,
    dna: CheckReport,
    briefs: CheckReport,
    has_dna_prompt: bool,
    has_briefs_prompt: bool,
    dna_request: Option<DnaRequest>,
    briefs_request: Option<BriefsRequest>,
    /// `<project>/profile.json`, the profile the app uses.
    profile: ProfileView,
    assets: AssetManifest,
    concepts: Vec<Value>,
    export: Option<ExportSummary>,
    creatives: Vec<CreativeView>,
}

#[derive(Serialize)]
struct ProfileView {
    path: String,
    exists: bool,
    error: Option<String>,
}

fn profile_path(project: &Path) -> PathBuf {
    project.join("profile.json")
}

fn build_view(project: &Path) -> CmdResult<ProjectView> {
    let ProjectCheck {
        analyses,
        dna,
        briefs,
    } = check_project(project).map_err(err)?;
    let packages = load_packages(project).map_err(err)?;
    let package_mode = packages.first().map(|p| p.info.mode);
    let mut videos = Vec::new();
    for (pkg, analysis) in packages.into_iter().zip(analyses) {
        let i = pkg.info;
        videos.push(VideoView {
            contact_sheets: i
                .contact_sheets
                .iter()
                .map(|s| pkg.dir.join(s).display().to_string())
                .collect(),
            dir: pkg.dir.display().to_string(),
            video_id: i.video_id,
            source_path: i.source_path,
            duration_sec: i.duration_sec,
            scenes: i.scenes,
            frames: i.frames,
            warnings: i.warnings,
            analysis,
        });
    }
    let dna_request: Option<DnaRequest> = read_json(&project.join("dna_request.json")).ok();
    let creative_dna: Option<Value> = read_json(&project.join("creative_dna.json")).ok();
    let mode = package_mode
        .or(dna_request.as_ref().map(|r| r.mode))
        .or_else(|| {
            creative_dna
                .as_ref()
                .and_then(|d| serde_json::from_value(d["mode"].clone()).ok())
        });
    let profile_file = profile_path(project);
    let profile = ProfileView {
        path: profile_file.display().to_string(),
        exists: profile_file.is_file(),
        error: match (profile_file.is_file(), mode) {
            (true, Some(m)) => load_profile(&profile_file, m).err().map(err),
            _ => None,
        },
    };
    let concepts = if dna.status.is_usable() {
        creative_dna
            .as_ref()
            .and_then(|d| d["concepts"].as_array().cloned())
            .unwrap_or_default()
    } else {
        Vec::new()
    };
    let export_dir = project.join("export");
    let creatives = read_json::<Value>(&export_dir.join("muse_input.json"))
        .ok()
        .and_then(|v| v["creatives"].as_array().cloned())
        .unwrap_or_default()
        .into_iter()
        .map(|c| CreativeView {
            creative_id: c["creative_id"].as_str().unwrap_or("").into(),
            title: c["title"].as_str().unwrap_or("").into(),
            aspect_ratio: c["aspect_ratio"].as_str().unwrap_or("").into(),
            status: c["status"].as_str().unwrap_or("").into(),
            prompt: c["prompt"].as_str().unwrap_or("").into(),
        })
        .collect();
    Ok(ProjectView {
        name: project
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default(),
        path: project.display().to_string(),
        mode,
        videos,
        dna,
        briefs,
        has_dna_prompt: project.join("dna_prompt.md").is_file(),
        has_briefs_prompt: project.join("briefs_prompt.md").is_file(),
        dna_request,
        briefs_request: read_json(&project.join("briefs_request.json")).ok(),
        profile,
        assets: load_manifest(project).map_err(err)?,
        concepts,
        export: read_json(&export_dir.join("report.json")).ok(),
        creatives,
    })
}

/// Opens (creating if needed) a project folder and lets the UI show images
/// from it.
#[tauri::command]
async fn open_project(app: AppHandle, path: String) -> CmdResult<ProjectView> {
    let project = PathBuf::from(&path);
    fs::create_dir_all(&project).map_err(err)?;
    app.asset_protocol_scope()
        .allow_directory(&project, true)
        .map_err(err)?;
    blocking(move || build_view(&project)).await
}

// -------------------------------------------------------------- preprocess

#[derive(Default)]
struct Running(Mutex<Option<Arc<AtomicBool>>>);

#[derive(Deserialize)]
struct PreprocessArgs {
    project: String,
    inputs: Vec<String>,
    mode: Mode,
    scene_threshold: f64,
    fps: f64,
    max_frames: usize,
    cols: u32,
    rows: u32,
    workers: usize,
    audio: bool,
    force: bool,
}

#[derive(Serialize, Clone)]
struct ProgressEvent {
    kind: &'static str,
    video_id: Option<String>,
    source: Option<String>,
    stage: Option<String>,
    status: Option<String>,
    error: Option<String>,
}

#[tauri::command]
async fn preprocess(
    app: AppHandle,
    running: State<'_, Running>,
    args: PreprocessArgs,
) -> CmdResult<BatchReport> {
    if !(args.scene_threshold > 0.0 && args.scene_threshold < 1.0) {
        return Err("Ngưỡng chuyển cảnh phải nằm trong khoảng 0 đến 1".into());
    }
    if !(args.fps > 0.0 && args.fps <= 10.0) {
        return Err("Frame/giây phải lớn hơn 0 và không quá 10".into());
    }
    let tools = tools(&app)?;
    let cancel = Arc::new(AtomicBool::new(false));
    {
        let mut slot = running.0.lock().unwrap();
        if slot.is_some() {
            return Err("Đang xử lý video, hãy đợi xong hoặc bấm Hủy".into());
        }
        *slot = Some(cancel.clone());
    }
    let handle = app.clone();
    let result = blocking(move || {
        let inputs: Vec<PathBuf> = args.inputs.iter().map(PathBuf::from).collect();
        let files = collect_inputs(&inputs);
        if files.is_empty() {
            return Err("Không tìm thấy video nào trong mục đã chọn".into());
        }
        let mut opts = PreprocessOptions::new(&args.project);
        opts.mode = args.mode;
        opts.scene_threshold = args.scene_threshold;
        opts.sampling = SamplingConfig {
            fps: args.fps,
            max_frames: args.max_frames.clamp(1, 500),
            ..Default::default()
        };
        opts.sheet = SheetConfig {
            cols: args.cols.clamp(1, 6),
            rows: args.rows.clamp(1, 6),
            ..Default::default()
        };
        opts.workers = args.workers.clamp(1, 8);
        opts.extract_audio = args.audio;
        opts.force = args.force;
        let emit = |e: ProgressEvent| {
            let _ = handle.emit("preprocess-progress", e);
        };
        let on_progress = |p: Progress| match p {
            Progress::Started { source, video_id } => emit(ProgressEvent {
                kind: "started",
                video_id: Some(video_id.into()),
                source: Some(source.display().to_string()),
                stage: None,
                status: None,
                error: None,
            }),
            Progress::Stage { video_id, stage } => emit(ProgressEvent {
                kind: "stage",
                video_id: Some(video_id.into()),
                source: None,
                stage: Some(stage.into()),
                status: None,
                error: None,
            }),
            Progress::Finished(r) => emit(ProgressEvent {
                kind: "finished",
                video_id: r.video_id.clone(),
                source: Some(r.source.clone()),
                stage: None,
                status: serde_json::to_value(r.status)
                    .ok()
                    .and_then(|v| v.as_str().map(String::from)),
                error: r.error.clone(),
            }),
        };
        run_batch(&tools, &files, &opts, &cancel, &on_progress).map_err(err)
    })
    .await;
    *running.0.lock().unwrap() = None;
    result
}

#[tauri::command]
fn cancel_preprocess(running: State<'_, Running>) {
    if let Some(flag) = running.0.lock().unwrap().as_ref() {
        flag.store(true, Ordering::Relaxed);
    }
}

// ------------------------------------------------------- ChatGPT round trip

#[tauri::command]
async fn read_project_text(project: String, rel: String) -> CmdResult<String> {
    blocking(move || {
        let path = inside(Path::new(&project), &rel)?;
        fs::read_to_string(path).map_err(err)
    })
    .await
}

/// Where a pasted answer goes: `analysis:<video_id>`, `dna` or `briefs`.
fn answer_target(project: &Path, target: &str) -> CmdResult<(PathBuf, &'static str)> {
    if let Some(id) = target.strip_prefix("analysis:") {
        if id.is_empty() || !id.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
            return Err("Mã video không hợp lệ".into());
        }
        let dir = project.join("references").join(id);
        if !dir.join("package.json").is_file() {
            return Err(format!("{id} không phải video của project này"));
        }
        return Ok((dir, "analysis"));
    }
    match target {
        "dna" => Ok((project.to_path_buf(), "creative_dna")),
        "briefs" => Ok((project.to_path_buf(), "briefs")),
        _ => Err(format!("Không rõ nơi lưu: {target}")),
    }
}

/// Saves a ChatGPT answer exactly as pasted (the checker strips code fences
/// and prose), drops older raw pastes, then re-checks the whole project.
#[tauri::command]
async fn save_answer(project: String, target: String, text: String) -> CmdResult<ProjectView> {
    blocking(move || {
        let project = PathBuf::from(project);
        let (dir, base) = answer_target(&project, &target)?;
        if text.trim().is_empty() {
            return Err("Câu trả lời đang trống".into());
        }
        for ext in ["txt", "md"] {
            let _ = fs::remove_file(dir.join(format!("{base}.{ext}")));
        }
        fs::write(dir.join(format!("{base}.json")), text).map_err(err)?;
        build_view(&project)
    })
    .await
}

#[tauri::command]
async fn refresh_project(project: String) -> CmdResult<ProjectView> {
    blocking(move || build_view(Path::new(&project))).await
}

#[tauri::command]
async fn make_dna_prompt(project: String, concepts: Option<usize>) -> CmdResult<ProjectView> {
    blocking(move || {
        let project = PathBuf::from(project);
        let profile = profile_path(&project);
        let profile = profile.is_file().then_some(profile);
        build_dna_prompt(&project, profile.as_deref(), concepts).map_err(err)?;
        build_view(&project)
    })
    .await
}

// ---------------------------------------------------------------- profile

/// Writes the example profile for the project's mode as `profile.json` if
/// there is none yet, or copies `from` over it.
#[tauri::command]
async fn set_profile(project: String, mode: Mode, from: Option<String>) -> CmdResult<ProjectView> {
    blocking(move || {
        let project = PathBuf::from(project);
        let dest = profile_path(&project);
        match from {
            Some(src) => {
                let text = fs::read_to_string(&src).map_err(err)?;
                serde_json::from_str::<Value>(text.trim_start_matches('\u{feff}'))
                    .map_err(|e| format!("{src} không phải JSON hợp lệ: {e}"))?;
                fs::write(&dest, text).map_err(err)?;
            }
            None if !dest.exists() => fs::write(&dest, example_profile(mode)).map_err(err)?,
            None => {}
        }
        build_view(&project)
    })
    .await
}

/// Checks the profile as a document so the UI can show issues inline.
#[tauri::command]
async fn check_profile(project: String, mode: Mode) -> CmdResult<CheckReport> {
    blocking(move || {
        let project = PathBuf::from(project);
        let schema = match mode {
            Mode::AppAds => rca_core::prompt::SCHEMA_APP_PROFILE,
            Mode::Tiktok => rca_core::prompt::SCHEMA_TIKTOK_PROFILE,
        };
        let spec = CheckSpec {
            dir: &project,
            base: "profile",
            subject: "Profile",
            schema,
            fix_context: String::new(),
        };
        check_document(&spec, |_| Findings::default()).map_err(err)
    })
    .await
}

// ----------------------------------------------------------- assets/briefs

#[tauri::command]
async fn add_assets(project: String, dir: String) -> CmdResult<ProjectView> {
    blocking(move || {
        let project = PathBuf::from(project);
        scan_assets(&project, Path::new(&dir)).map_err(err)?;
        build_view(&project)
    })
    .await
}

#[tauri::command]
async fn update_asset(
    project: String,
    asset_id: String,
    kind: AssetKind,
    description: String,
) -> CmdResult<ProjectView> {
    blocking(move || {
        let project = PathBuf::from(project);
        let mut manifest = load_manifest(&project).map_err(err)?;
        let asset = manifest
            .assets
            .iter_mut()
            .find(|a| a.asset_id == asset_id)
            .ok_or_else(|| format!("Không có asset {asset_id}"))?;
        asset.kind = kind;
        asset.description = description;
        write_json(&manifest_path(&project), &manifest).map_err(err)?;
        build_view(&project)
    })
    .await
}

#[derive(Deserialize)]
struct BriefArgs {
    project: String,
    duration_sec: Option<f64>,
    ratios: Option<Vec<String>>,
    language: Option<String>,
    concept_ids: Option<Vec<String>>,
    ai_story: Option<bool>,
    no_voiceover: Option<bool>,
}

#[derive(Serialize)]
struct BriefPromptResult {
    view: ProjectView,
    warnings: Vec<String>,
}

#[tauri::command]
async fn make_briefs_prompt(args: BriefArgs) -> CmdResult<BriefPromptResult> {
    blocking(move || {
        let project = PathBuf::from(&args.project);
        let opts = BriefsOptions {
            profile: profile_path(&project),
            duration_sec: args.duration_sec,
            ratios: args.ratios,
            language: args.language.filter(|l| !l.trim().is_empty()),
            concept_ids: args.concept_ids,
            ai_story: args.ai_story.unwrap_or(false),
            no_voiceover: args.no_voiceover.unwrap_or(false),
        };
        let p = build_briefs_prompt(&project, &opts).map_err(err)?;
        Ok(BriefPromptResult {
            view: build_view(&project)?,
            warnings: p.warnings,
        })
    })
    .await
}

#[tauri::command]
async fn export_package(project: String, copy_assets: bool) -> CmdResult<ProjectView> {
    blocking(move || {
        let project = PathBuf::from(project);
        export(&project, copy_assets).map_err(err)?;
        build_view(&project)
    })
    .await
}

// ------------------------------------------------------------ open things

#[tauri::command]
fn open_in_explorer(app: AppHandle, project: String, rel: String) -> CmdResult<()> {
    let path = inside(Path::new(&project), &rel)?;
    app.opener()
        .open_path(path.display().to_string(), None::<&str>)
        .map_err(err)
}

/// Only fixed destinations: ChatGPT, or the Muse address from settings.
#[tauri::command]
fn open_service(app: AppHandle, service: String) -> CmdResult<()> {
    let url = match service.as_str() {
        "chatgpt" => "https://chatgpt.com/".to_string(),
        "muse" => {
            let url = load_settings(&app).muse_url.trim().to_string();
            if !url.starts_with("https://") {
                return Err("Hãy nhập địa chỉ Muse (https://…) trong Cài đặt trước".into());
            }
            url
        }
        _ => return Err(format!("Không rõ dịch vụ {service}")),
    };
    app.opener().open_url(url, None::<&str>).map_err(err)
}

pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .manage(Running::default())
        .invoke_handler(tauri::generate_handler![
            app_info,
            get_settings,
            save_settings,
            open_project,
            refresh_project,
            preprocess,
            cancel_preprocess,
            read_project_text,
            save_answer,
            make_dna_prompt,
            set_profile,
            check_profile,
            add_assets,
            update_asset,
            make_briefs_prompt,
            export_package,
            open_in_explorer,
            open_service,
        ])
        .run(tauri::generate_context!())
        .expect("error while running Rust Creative Analyzer");
}
