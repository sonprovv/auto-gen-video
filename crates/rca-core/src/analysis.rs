//! Stage 2a: checking each `analysis.json` that ChatGPT returned against the
//! schema and against the package the video was built from.

use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

use serde_json::Value;

use crate::check::{check_document, CheckReport, CheckSpec, Findings};
use crate::error::{IoContext, Result};
use crate::preprocess::{read_json, FrameRecord, PackageInfo};
use crate::prompt::SCHEMA_REFERENCE_ANALYSIS;

/// Timeline slack in seconds: ChatGPT reads times off labels and rounds.
const TOLERANCE: f64 = 0.5;

pub struct RefPackage {
    pub dir: PathBuf,
    pub info: PackageInfo,
    pub frames: Vec<FrameRecord>,
}

impl RefPackage {
    pub fn load(dir: &Path) -> Result<Self> {
        let info: PackageInfo = read_json(&dir.join("package.json"))?;
        let manifest: Value = read_json(&dir.join("frame_manifest.json"))?;
        let frames: Vec<FrameRecord> = serde_json::from_value(manifest["frames"].clone())?;
        Ok(Self {
            dir: dir.to_path_buf(),
            info,
            frames,
        })
    }
}

/// Every complete package under `<project>/references`, sorted by video ID.
/// Folders without `package.json` (interrupted runs) are skipped.
pub fn load_packages(project: &Path) -> Result<Vec<RefPackage>> {
    let refs = project.join("references");
    let mut out = Vec::new();
    if !refs.is_dir() {
        return Ok(out);
    }
    for entry in fs::read_dir(&refs).at(&refs)?.flatten() {
        let dir = entry.path();
        if dir.join("package.json").is_file() {
            out.push(RefPackage::load(&dir)?);
        }
    }
    out.sort_by(|a, b| a.info.video_id.cmp(&b.info.video_id));
    Ok(out)
}

pub fn check_analysis(pkg: &RefPackage) -> Result<CheckReport> {
    let first = pkg
        .frames
        .first()
        .map(|f| f.frame_id.as_str())
        .unwrap_or("-");
    let last = pkg
        .frames
        .last()
        .map(|f| f.frame_id.as_str())
        .unwrap_or("-");
    let spec = CheckSpec {
        dir: &pkg.dir,
        base: "analysis",
        subject: &pkg.info.video_id,
        schema: SCHEMA_REFERENCE_ANALYSIS,
        fix_context: format!(
            "Thông tin đúng: video_id = \"{}\", mode = \"{}\", thời lượng {:.2} giây, frame hợp lệ từ {first} đến {last}.",
            pkg.info.video_id,
            pkg.info.mode.as_str(),
            pkg.info.duration_sec
        ),
    };
    check_document(&spec, |v| semantic_checks(v, pkg))
}

/// Accepts `frame_00007`, `frame_7`, `#07` or `7` for frame 7.
fn frame_index(id: &str) -> Option<usize> {
    let digits = id
        .strip_prefix("frame_")
        .or_else(|| id.strip_prefix('#'))
        .unwrap_or(id);
    digits.parse().ok()
}

fn semantic_checks(v: &Value, pkg: &RefPackage) -> Findings {
    let mut f = Findings::default();
    let duration = pkg.info.duration_sec;

    if let Some(id) = v["video_id"].as_str() {
        if id != pkg.info.video_id {
            f.error(
                "$.video_id",
                format!(
                    "must be \"{}\" (this folder), got \"{id}\"",
                    pkg.info.video_id
                ),
            );
        }
    }
    if let Some(mode) = v["mode"].as_str() {
        if mode != pkg.info.mode.as_str() {
            f.error(
                "$.mode",
                format!("must be \"{}\", got \"{mode}\"", pkg.info.mode.as_str()),
            );
        }
    }
    if let Some(d) = v["duration_sec"].as_f64() {
        if (d - duration).abs() > TOLERANCE.max(duration * 0.05) {
            f.warn(
                "$.duration_sec",
                format!("{d}s differs from the file's {duration:.2}s"),
            );
        }
    }

    let scenes = v["scenes"].as_array().map(Vec::as_slice).unwrap_or(&[]);
    let mut ids = HashSet::new();
    let mut prev: Option<(f64, f64)> = None;
    let mut any_audio_text = false;
    for (i, s) in scenes.iter().enumerate() {
        let path = format!("$.scenes[{i}]");
        if let Some(id) = s["id"].as_str() {
            if !ids.insert(id) {
                f.error(format!("{path}.id"), format!("duplicate scene id \"{id}\""));
            }
        }
        if !s["audio_description"].is_null() {
            any_audio_text = true;
        }
        let (Some(start), Some(end)) = (s["start_sec"].as_f64(), s["end_sec"].as_f64()) else {
            continue;
        };
        if start >= end {
            f.error(
                &path,
                format!("start_sec {start} must be before end_sec {end}"),
            );
        }
        if end > duration + TOLERANCE {
            f.error(
                format!("{path}.end_sec"),
                format!("{end}s is past the end of the video ({duration:.2}s)"),
            );
        }
        match prev {
            None if start > TOLERANCE => f.warn(
                format!("{path}.start_sec"),
                format!("0–{start}s is not covered by any scene"),
            ),
            Some((p_start, p_end)) => {
                if start < p_start {
                    f.error(
                        format!("{path}.start_sec"),
                        "scenes are not in ascending order",
                    );
                } else if start < p_end - 0.05 {
                    f.error(
                        format!("{path}.start_sec"),
                        format!("overlaps the previous scene (which ends at {p_end}s)"),
                    );
                } else if start > p_end + TOLERANCE {
                    f.warn(
                        format!("{path}.start_sec"),
                        format!("{p_end}–{start}s is not covered by any scene"),
                    );
                }
            }
            None => {}
        }
        prev = Some((start, end));

        if let Some(evidence) = s["evidence"].as_array() {
            for (j, e) in evidence.iter().enumerate() {
                let Some(text) = e.as_str() else { continue };
                let epath = format!("{path}.evidence[{j}]");
                match frame_index(text).and_then(|n| pkg.frames.iter().find(|fr| fr.index == n)) {
                    None => f.error(epath, format!("\"{text}\" is not a frame of this video")),
                    Some(fr)
                        if fr.time_sec < start - TOLERANCE || fr.time_sec > end + TOLERANCE =>
                    {
                        f.warn(
                            epath,
                            format!(
                                "{} is at {}s, outside this scene ({start}–{end}s)",
                                fr.frame_id, fr.time_sec
                            ),
                        )
                    }
                    Some(_) => {}
                }
            }
        }
    }
    if let Some((_, end)) = prev {
        if end < duration - TOLERANCE {
            f.warn(
                "$.scenes",
                format!("scenes stop at {end}s but the video lasts {duration:.2}s"),
            );
        }
    }

    if any_audio_text && v["coverage"]["audio"] == Value::Bool(false) {
        f.warn(
            "$.coverage.audio",
            "audio is described although coverage.audio is false",
        );
    }
    let mode_key = pkg.info.mode.as_str();
    if v.get(mode_key).is_none_or(Value::is_null) {
        f.warn(
            format!("$.{mode_key}"),
            format!("\"{mode_key}\" details are empty for a {mode_key} video"),
        );
    }
    f
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frame_ids() {
        assert_eq!(frame_index("frame_00007"), Some(7));
        assert_eq!(frame_index("frame_7"), Some(7));
        assert_eq!(frame_index("#07"), Some(7));
        assert_eq!(frame_index("12"), Some(12));
        assert_eq!(frame_index("f7"), None);
    }
}
