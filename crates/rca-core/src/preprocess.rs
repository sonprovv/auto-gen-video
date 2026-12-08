//! Stage 1 of the plan: import a batch of reference videos and build one
//! analysis package per video. A broken file fails on its own and never stops
//! the rest of the batch.

use std::collections::HashMap;
use std::fs;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::contact_sheet::{build_sheets, SheetCell, SheetConfig};
use crate::error::{IoContext, RcaError, Result};
use crate::ffmpeg::{run, FfmpegTools};
use crate::hash::{sha256_file, sha256_str};
use crate::metadata::{probe, VideoMetadata};
use crate::prompt::{build_analysis_prompt, AnalysisPromptInput};
use crate::sampler::{plan_frames, FrameRole, SamplingConfig};
use crate::scene::{build_scenes, detect_cuts, Scene};
use crate::{format_timestamp, round_ms, Mode, PREPROCESS_VERSION};

pub const VIDEO_EXTENSIONS: &[&str] = &["mp4", "mov", "mkv", "webm", "m4v"];

/// Files written by preprocessing. Anything else in a reference folder (for
/// example an imported `analysis.json`) is left alone on reprocessing.
const GENERATED_FILES: &[&str] = &[
    "package.json",
    "metadata.json",
    "scene_list.json",
    "frame_manifest.json",
    "prompt.md",
    "audio.mp3",
];

#[derive(Clone, Debug)]
pub struct PreprocessOptions {
    pub out_dir: PathBuf,
    pub mode: Mode,
    pub scene_threshold: f64,
    pub min_scene_sec: f64,
    pub sampling: SamplingConfig,
    pub sheet: SheetConfig,
    /// Extracted frames are downscaled so their longer side fits this.
    pub frame_long_side: u32,
    pub workers: usize,
    pub extract_audio: bool,
    pub force: bool,
}

impl PreprocessOptions {
    pub fn new(out_dir: impl Into<PathBuf>) -> Self {
        Self {
            out_dir: out_dir.into(),
            mode: Mode::AppAds,
            scene_threshold: 0.30,
            min_scene_sec: 0.25,
            sampling: SamplingConfig::default(),
            sheet: SheetConfig::default(),
            frame_long_side: 1280,
            workers: 2,
            extract_audio: false,
            force: false,
        }
    }

    fn fingerprint(&self) -> String {
        let s = format!(
            "{}|{}|{:.3}|{:.3}|{}|{}|{:.3}|{}|{}|{}|{}|{}",
            PREPROCESS_VERSION,
            self.mode.as_str(),
            self.scene_threshold,
            self.min_scene_sec,
            self.sampling.fps,
            self.sampling.max_frames,
            self.sampling.min_gap_sec,
            self.sheet.cols,
            self.sheet.rows,
            self.sheet.cell_long_side,
            self.frame_long_side,
            self.extract_audio,
        );
        sha256_str(&s)[..16].to_string()
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct FrameRecord {
    pub frame_id: String,
    /// 1-based, matches the `#NN` label on the contact sheet.
    pub index: usize,
    pub time_sec: f64,
    pub timestamp: String,
    pub scene_id: String,
    pub roles: Vec<FrameRole>,
    pub file: String,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct PackageInfo {
    pub schema: String,
    pub video_id: String,
    pub mode: Mode,
    pub source_path: String,
    pub sha256: String,
    pub preprocess_version: String,
    pub settings_fingerprint: String,
    pub created_unix: u64,
    pub duration_sec: f64,
    pub scenes: usize,
    pub frames: usize,
    pub contact_sheets: Vec<String>,
    pub audio: Option<String>,
    pub prompt: String,
    pub warnings: Vec<String>,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum VideoStatus {
    Processed,
    Cached,
    Duplicate,
    Failed,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct VideoReport {
    pub source: String,
    pub status: VideoStatus,
    pub video_id: Option<String>,
    pub sha256: Option<String>,
    pub duplicate_of: Option<String>,
    pub error: Option<String>,
    pub duration_sec: Option<f64>,
    pub scenes: usize,
    pub frames: usize,
    pub contact_sheets: usize,
    pub warnings: Vec<String>,
}

impl VideoReport {
    fn new(source: &Path, status: VideoStatus) -> Self {
        Self {
            source: source.display().to_string(),
            status,
            video_id: None,
            sha256: None,
            duplicate_of: None,
            error: None,
            duration_sec: None,
            scenes: 0,
            frames: 0,
            contact_sheets: 0,
            warnings: Vec::new(),
        }
    }

    fn failed(source: &Path, err: impl ToString) -> Self {
        let mut r = Self::new(source, VideoStatus::Failed);
        r.error = Some(err.to_string());
        r
    }

    fn from_package(source: &Path, status: VideoStatus, pkg: &PackageInfo) -> Self {
        let mut r = Self::new(source, status);
        r.video_id = Some(pkg.video_id.clone());
        r.sha256 = Some(pkg.sha256.clone());
        r.duration_sec = Some(pkg.duration_sec);
        r.scenes = pkg.scenes;
        r.frames = pkg.frames;
        r.contact_sheets = pkg.contact_sheets.len();
        r.warnings = pkg.warnings.clone();
        r
    }
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct BatchReport {
    pub preprocess_version: String,
    pub out_dir: String,
    pub total: usize,
    pub processed: usize,
    pub cached: usize,
    pub duplicates: usize,
    pub failed: usize,
    pub videos: Vec<VideoReport>,
}

pub enum Progress<'a> {
    Started {
        source: &'a Path,
        video_id: &'a str,
    },
    Stage {
        video_id: &'a str,
        stage: &'static str,
    },
    Finished(&'a VideoReport),
}

/// Expands folders (recursively, video extensions only, sorted). Files named
/// explicitly are kept whatever their extension, so a bad file is reported
/// instead of silently dropped.
pub fn collect_inputs(paths: &[PathBuf]) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for p in paths {
        // Absolute, so package.json still points at the source when the
        // project is opened from another folder or by the desktop app.
        let p = &std::path::absolute(p).unwrap_or_else(|_| p.clone());
        if p.is_dir() {
            walk(p, &mut out);
        } else {
            out.push(p.clone());
        }
    }
    out
}

fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let mut paths: Vec<PathBuf> = entries.filter_map(|e| e.ok().map(|e| e.path())).collect();
    paths.sort();
    for p in paths {
        if p.is_dir() {
            walk(&p, out);
        } else if is_video(&p) {
            out.push(p);
        }
    }
}

pub fn is_video(p: &Path) -> bool {
    p.extension()
        .and_then(|e| e.to_str())
        .map(|e| VIDEO_EXTENSIONS.contains(&e.to_ascii_lowercase().as_str()))
        .unwrap_or(false)
}

/// Stable ID derived from content, so the same file always maps to the same
/// reference folder.
pub fn video_id_for(sha256: &str) -> String {
    format!("ref_{}", &sha256[..10])
}

pub fn run_batch(
    tools: &FfmpegTools,
    inputs: &[PathBuf],
    opts: &PreprocessOptions,
    cancel: &AtomicBool,
    progress: &(dyn Fn(Progress) + Sync),
) -> Result<BatchReport> {
    let refs_dir = opts.out_dir.join("references");
    fs::create_dir_all(&refs_dir).at(&refs_dir)?;
    let workers = opts.workers.clamp(1, 16);

    // Phase 1: hash everything, then drop duplicates before any FFmpeg work.
    let hashes = parallel_map(inputs, workers, |p| sha256_file(p));
    let mut reports: Vec<Option<VideoReport>> = vec![None; inputs.len()];
    let mut seen: HashMap<String, String> = HashMap::new();
    let mut jobs: Vec<(usize, String)> = Vec::new();
    for (i, h) in hashes.into_iter().enumerate() {
        match h {
            Err(e) => reports[i] = Some(VideoReport::failed(&inputs[i], e)),
            Ok(hash) => {
                if let Some(first) = seen.get(&hash) {
                    let mut r = VideoReport::new(&inputs[i], VideoStatus::Duplicate);
                    r.video_id = Some(video_id_for(&hash));
                    r.duplicate_of = Some(first.clone());
                    r.sha256 = Some(hash);
                    reports[i] = Some(r);
                } else {
                    seen.insert(hash.clone(), inputs[i].display().to_string());
                    jobs.push((i, hash));
                }
            }
        }
    }
    for r in reports.iter().flatten() {
        progress(Progress::Finished(r));
    }

    // Phase 2: build packages.
    let results = parallel_map(&jobs, workers, |(i, hash)| {
        let source = &inputs[*i];
        let report = if cancel.load(Ordering::Relaxed) {
            VideoReport::failed(source, RcaError::Cancelled)
        } else {
            let outcome = catch_unwind(AssertUnwindSafe(|| {
                process_one(tools, source, hash, opts, cancel, progress)
            }));
            match outcome {
                Ok(Ok(r)) => r,
                Ok(Err(e)) => VideoReport::failed(source, e),
                Err(_) => VideoReport::failed(source, "internal error (panic)"),
            }
        };
        let mut report = report;
        report.sha256.get_or_insert_with(|| hash.clone());
        report.video_id.get_or_insert_with(|| video_id_for(hash));
        progress(Progress::Finished(&report));
        report
    });
    for ((i, _), r) in jobs.iter().zip(results) {
        reports[*i] = Some(r);
    }

    let videos: Vec<VideoReport> = reports.into_iter().flatten().collect();
    let count = |s: VideoStatus| videos.iter().filter(|v| v.status == s).count();
    let report = BatchReport {
        preprocess_version: PREPROCESS_VERSION.into(),
        out_dir: opts.out_dir.display().to_string(),
        total: videos.len(),
        processed: count(VideoStatus::Processed),
        cached: count(VideoStatus::Cached),
        duplicates: count(VideoStatus::Duplicate),
        failed: count(VideoStatus::Failed),
        videos,
    };
    write_json(&opts.out_dir.join("preprocess_report.json"), &report)?;
    Ok(report)
}

/// The `refs.json` entry for `source` (written by scripts/fetch-refs.mjs in
/// the download folder), matched by file name. Only descriptive fields are
/// kept; a missing or unreadable index is simply no information.
fn source_info(source: &Path) -> Option<serde_json::Value> {
    let index = source.parent()?.join("refs.json");
    let text = fs::read_to_string(index).ok()?;
    let index: serde_json::Value =
        serde_json::from_str(text.trim_start_matches('\u{feff}')).ok()?;
    let name = source.file_name()?.to_string_lossy().to_lowercase();
    let entry = index["refs"].as_array()?.iter().find(|r| {
        r["file"]
            .as_str()
            .and_then(|f| {
                Path::new(f)
                    .file_name()
                    .map(|n| n.to_string_lossy().to_lowercase())
            })
            .is_some_and(|n| n == name)
    })?;
    let mut out = serde_json::Map::new();
    for key in ["url", "uploader", "title", "views", "likes", "fetched_at"] {
        if let Some(v) = entry.get(key).filter(|v| !v.is_null()) {
            out.insert(key.into(), v.clone());
        }
    }
    Some(serde_json::Value::Object(out))
}

fn process_one(
    tools: &FfmpegTools,
    source: &Path,
    hash: &str,
    opts: &PreprocessOptions,
    cancel: &AtomicBool,
    progress: &(dyn Fn(Progress) + Sync),
) -> Result<VideoReport> {
    let video_id = video_id_for(hash);
    let id = video_id.as_str();
    let dir = opts.out_dir.join("references").join(id);
    let fingerprint = opts.fingerprint();
    progress(Progress::Started {
        source,
        video_id: id,
    });

    if !opts.force {
        if let Ok(pkg) = read_json::<PackageInfo>(&dir.join("package.json")) {
            if pkg.sha256 == hash
                && pkg.settings_fingerprint == fingerprint
                && pkg.contact_sheets.iter().all(|s| dir.join(s).is_file())
            {
                return Ok(VideoReport::from_package(source, VideoStatus::Cached, &pkg));
            }
        }
    }
    clean_generated(&dir)?;
    let frames_dir = dir.join("frames");
    fs::create_dir_all(&frames_dir).at(&frames_dir)?;
    let check = || {
        if cancel.load(Ordering::Relaxed) {
            Err(RcaError::Cancelled)
        } else {
            Ok(())
        }
    };
    let mut warnings = Vec::new();

    progress(Progress::Stage {
        video_id: id,
        stage: "probe",
    });
    let meta = probe(tools, source)?;
    if meta.maybe_vfr {
        warnings.push(
            "variable frame rate suspected; timestamps come from seeking, not frame numbers".into(),
        );
    }
    let source_info = source_info(source);
    write_json(
        &dir.join("metadata.json"),
        &serde_json::json!({
            "video_id": id,
            "source_path": source.display().to_string(),
            "file_name": source.file_name().map(|n| n.to_string_lossy().into_owned()),
            "sha256": hash,
            "metadata": &meta,
            "source_info": &source_info,
        }),
    )?;
    check()?;

    progress(Progress::Stage {
        video_id: id,
        stage: "scenes",
    });
    let cuts: Vec<f64> = detect_cuts(tools, source, opts.scene_threshold)?
        .into_iter()
        .map(|t| t - meta.start_time_sec)
        .collect();
    let scenes = build_scenes(&cuts, meta.duration_sec, opts.min_scene_sec);
    write_json(
        &dir.join("scene_list.json"),
        &serde_json::json!({
            "video_id": id,
            "scene_threshold": opts.scene_threshold,
            "raw_cuts_sec": cuts.iter().map(|c| round_ms(*c)).collect::<Vec<_>>(),
            "scenes": &scenes,
        }),
    )?;
    check()?;

    progress(Progress::Stage {
        video_id: id,
        stage: "frames",
    });
    let frames = extract_frames(
        tools,
        source,
        &meta,
        &scenes,
        opts,
        &frames_dir,
        &mut warnings,
        &check,
    )?;
    write_json(
        &dir.join("frame_manifest.json"),
        &serde_json::json!({ "video_id": id, "frames": &frames }),
    )?;

    progress(Progress::Stage {
        video_id: id,
        stage: "contact_sheets",
    });
    let cells: Vec<SheetCell> = frames
        .iter()
        .map(|f| SheetCell {
            image_path: dir.join(&f.file),
            label: format!("#{:02} {}", f.index, format_timestamp(f.time_sec)),
        })
        .collect();
    let aspect = meta.width as f64 / meta.height as f64;
    let sheets = build_sheets(&cells, aspect, &opts.sheet, &dir)?;
    check()?;

    let mut audio = None;
    if opts.extract_audio {
        if meta.has_audio {
            progress(Progress::Stage {
                video_id: id,
                stage: "audio",
            });
            let out = dir.join("audio.mp3");
            let mut cmd = tools.ffmpeg_cmd();
            cmd.args(["-loglevel", "error", "-i"])
                .arg(source)
                .args(["-vn", "-ac", "1", "-b:a", "96k", "-y"])
                .arg(&out);
            run(cmd)?;
            audio = Some("audio.mp3".to_string());
        } else {
            warnings.push("no audio stream".into());
        }
    }

    let prompt = build_analysis_prompt(&AnalysisPromptInput {
        video_id: id,
        mode: opts.mode,
        metadata: &meta,
        scene_threshold: opts.scene_threshold,
        scenes: &scenes,
        frames: &frames,
        contact_sheets: &sheets,
        source_info: source_info.as_ref(),
    });
    let prompt_path = dir.join("prompt.md");
    fs::write(&prompt_path, prompt).at(&prompt_path)?;

    // Written last: its presence marks a complete package for the cache.
    let pkg = PackageInfo {
        schema: "rca.package/1".into(),
        video_id: video_id.clone(),
        mode: opts.mode,
        source_path: source.display().to_string(),
        sha256: hash.to_string(),
        preprocess_version: PREPROCESS_VERSION.into(),
        settings_fingerprint: fingerprint,
        created_unix: SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0),
        duration_sec: meta.duration_sec,
        scenes: scenes.len(),
        frames: frames.len(),
        contact_sheets: sheets,
        audio,
        prompt: "prompt.md".into(),
        warnings,
    };
    write_json(&dir.join("package.json"), &pkg)?;
    Ok(VideoReport::from_package(
        source,
        VideoStatus::Processed,
        &pkg,
    ))
}

#[allow(clippy::too_many_arguments)]
fn extract_frames(
    tools: &FfmpegTools,
    source: &Path,
    meta: &VideoMetadata,
    scenes: &[Scene],
    opts: &PreprocessOptions,
    frames_dir: &Path,
    warnings: &mut Vec<String>,
    check: &dyn Fn() -> Result<()>,
) -> Result<Vec<FrameRecord>> {
    let scale = scale_filter(meta.width, meta.height, opts.frame_long_side);
    let plan = plan_frames(meta.duration_sec, scenes, &opts.sampling);
    let mut frames = Vec::with_capacity(plan.len());
    for planned in plan {
        check()?;
        let index = frames.len() + 1;
        let frame_id = format!("frame_{index:05}");
        let file_name = format!("{frame_id}.jpg");
        let out = frames_dir.join(&file_name);
        // Seeking near the end can yield nothing; retry a little earlier.
        let mut got = None;
        for t in [planned.time_sec, (planned.time_sec - 0.5).max(0.0)] {
            if extract_frame(tools, source, t, scale.as_deref(), &out).is_ok() && out.is_file() {
                got = Some(t);
                break;
            }
        }
        let Some(t) = got else {
            warnings.push(format!(
                "could not extract frame at {:.3}s",
                planned.time_sec
            ));
            continue;
        };
        frames.push(FrameRecord {
            frame_id,
            index,
            time_sec: round_ms(t),
            timestamp: format_timestamp(t),
            scene_id: planned.scene_id,
            roles: planned.roles,
            file: format!("frames/{file_name}"),
        });
    }
    if frames.is_empty() {
        return Err(RcaError::NoFrames);
    }
    Ok(frames)
}

fn extract_frame(
    tools: &FfmpegTools,
    source: &Path,
    t: f64,
    scale: Option<&str>,
    out: &Path,
) -> Result<()> {
    let _ = fs::remove_file(out);
    let mut cmd = tools.ffmpeg_cmd();
    cmd.args(["-loglevel", "error", "-ss", &format!("{t:.3}"), "-i"])
        .arg(source)
        .args(["-map", "0:v:0", "-frames:v", "1"]);
    if let Some(s) = scale {
        cmd.args(["-vf", s]);
    }
    cmd.args(["-q:v", "3", "-update", "1", "-y"]).arg(out);
    run(cmd).map(|_| ())
}

/// FFmpeg auto-rotates before filters run, so display size decides the axis.
fn scale_filter(width: u32, height: u32, long_side: u32) -> Option<String> {
    if width.max(height) <= long_side {
        None
    } else if width >= height {
        Some(format!("scale={long_side}:-2"))
    } else {
        Some(format!("scale=-2:{long_side}"))
    }
}

fn clean_generated(dir: &Path) -> Result<()> {
    if !dir.exists() {
        return fs::create_dir_all(dir).at(dir);
    }
    let frames = dir.join("frames");
    if frames.exists() {
        fs::remove_dir_all(&frames).at(&frames)?;
    }
    for entry in fs::read_dir(dir).at(dir)?.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        let is_sheet = name.starts_with("contact_") && name.ends_with(".jpg");
        if is_sheet || GENERATED_FILES.contains(&name.as_str()) {
            fs::remove_file(entry.path()).at(&entry.path())?;
        }
    }
    Ok(())
}

/// Runs `f` over `items` on up to `workers` threads, keeping input order.
fn parallel_map<T: Sync, R: Send>(
    items: &[T],
    workers: usize,
    f: impl Fn(&T) -> R + Sync,
) -> Vec<R> {
    let next = AtomicUsize::new(0);
    let results: Mutex<Vec<Option<R>>> = Mutex::new((0..items.len()).map(|_| None).collect());
    std::thread::scope(|s| {
        for _ in 0..workers.min(items.len()).max(1) {
            s.spawn(|| loop {
                let i = next.fetch_add(1, Ordering::Relaxed);
                if i >= items.len() {
                    break;
                }
                let r = f(&items[i]);
                results.lock().unwrap()[i] = Some(r);
            });
        }
    });
    results
        .into_inner()
        .unwrap()
        .into_iter()
        .map(|r| r.expect("every item processed"))
        .collect()
}

pub fn write_json<T: Serialize + ?Sized>(path: &Path, value: &T) -> Result<()> {
    let tmp = path.with_extension("json.tmp");
    fs::write(&tmp, serde_json::to_vec_pretty(value)?).at(&tmp)?;
    fs::rename(&tmp, path).at(path)
}

pub fn read_json<T: for<'de> Deserialize<'de>>(path: &Path) -> Result<T> {
    let bytes = fs::read(path).at(path)?;
    Ok(serde_json::from_slice(&bytes)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn source_info_comes_from_refs_json_next_to_the_video() {
        let tmp = crate::testutil::TempDir::new();
        let video = tmp.path().join("123.mp4");
        fs::write(&video, b"x").unwrap();
        assert!(source_info(&video).is_none());
        fs::write(
            tmp.path().join("refs.json"),
            r#"{"refs":[{"id":"9","file":"C:\\elsewhere\\9.mp4","views":1},
                        {"id":"123","file":"D:\\old\\path\\123.MP4","url":"https://t/123","views":87400,"likes":null,"duration_sec":20}]}"#,
        )
        .unwrap();
        let info = source_info(&video).unwrap();
        assert_eq!(info["url"], "https://t/123");
        assert_eq!(info["views"], 87400);
        assert!(info.get("likes").is_none() && info.get("duration_sec").is_none());
    }

    #[test]
    fn scale_only_when_needed() {
        assert_eq!(scale_filter(720, 1280, 1280), None);
        assert_eq!(
            scale_filter(1080, 1920, 1280).as_deref(),
            Some("scale=-2:1280")
        );
        assert_eq!(
            scale_filter(3840, 2160, 1280).as_deref(),
            Some("scale=1280:-2")
        );
    }

    #[test]
    fn video_extensions() {
        assert!(is_video(Path::new("a/B.MP4")));
        assert!(is_video(Path::new("clip.webm")));
        assert!(!is_video(Path::new("notes.txt")));
        assert!(!is_video(Path::new("noext")));
    }

    #[test]
    fn parallel_map_keeps_order() {
        let items: Vec<u32> = (0..50).collect();
        assert_eq!(
            parallel_map(&items, 4, |x| x * 2),
            (0..50).map(|x| x * 2).collect::<Vec<_>>()
        );
        assert!(parallel_map(&Vec::<u32>::new(), 4, |x| *x).is_empty());
    }

    #[test]
    fn fingerprint_changes_with_settings() {
        let a = PreprocessOptions::new("out");
        let mut b = a.clone();
        b.scene_threshold = 0.4;
        assert_ne!(a.fingerprint(), b.fingerprint());
        assert_eq!(
            a.fingerprint(),
            PreprocessOptions::new("other").fingerprint()
        );
    }
}
