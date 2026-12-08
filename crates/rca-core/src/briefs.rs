//! Stage 4 of the plan: Template C turns the Creative DNA, the profile and
//! the real assets into one production brief per concept; the returned
//! `briefs.json` is checked before export.

use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::assets::{load_manifest, AssetManifest};
use crate::check::{check_document, str_list, CheckReport, CheckSpec, Findings};
use crate::dna::check_dna;
use crate::error::{IoContext, RcaError, Result};
use crate::preprocess::{read_json, write_json};
use crate::profile::load_profile;
use crate::prompt::{render, SCHEMA_BRIEFS, TEMPLATE_MUSE_BRIEFS};
use crate::Mode;

/// Ratios Muse-style services accept, with the output size we suggest.
pub const RATIOS: &[(&str, u32, u32)] = &[
    ("9:16", 1080, 1920),
    ("16:9", 1920, 1080),
    ("1:1", 1080, 1080),
    ("4:5", 1080, 1350),
];

/// Timelines are read off a storyboard written by a person or a model.
const TOLERANCE: f64 = 0.25;

pub fn ratio_size(ratio: &str) -> Option<(u32, u32)> {
    RATIOS.iter().find(|r| r.0 == ratio).map(|r| (r.1, r.2))
}

pub struct ModePreset {
    pub duration_sec: f64,
    pub duration_options: &'static [f64],
    pub ratios: &'static [&'static str],
}

pub fn preset(mode: Mode) -> ModePreset {
    match mode {
        Mode::AppAds => ModePreset {
            duration_sec: 15.0,
            duration_options: &[10.0, 15.0, 20.0, 30.0, 60.0],
            ratios: &["9:16", "16:9", "1:1"],
        },
        Mode::Tiktok => ModePreset {
            duration_sec: 30.0,
            duration_options: &[15.0, 30.0, 60.0],
            ratios: &["9:16"],
        },
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct BriefsRequest {
    pub mode: Mode,
    pub duration_sec: f64,
    pub language: String,
    pub ratios: Vec<String>,
    pub concept_ids: Vec<String>,
    pub profile: String,
    /// The profile states a price, so prices in briefs are not flagged.
    pub profile_has_pricing: bool,
}

#[derive(Default, Clone, Debug)]
pub struct BriefsOptions {
    pub profile: PathBuf,
    pub duration_sec: Option<f64>,
    pub ratios: Option<Vec<String>>,
    pub language: Option<String>,
    pub concept_ids: Option<Vec<String>>,
}

#[derive(Debug)]
pub struct BriefsPrompt {
    pub prompt_file: String,
    pub request: BriefsRequest,
    pub warnings: Vec<String>,
}

pub fn build_briefs_prompt(project: &Path, opts: &BriefsOptions) -> Result<BriefsPrompt> {
    let dna_report = check_dna(project)?;
    if !dna_report.status.is_usable() {
        return Err(RcaError::Invalid(
            "creative_dna.json is missing or invalid; run `rca dna` and `rca check` first".into(),
        ));
    }
    let dna: Value = read_json(&project.join("creative_dna.json"))?;
    let mode: Mode = serde_json::from_value(dna["mode"].clone())?;
    let preset = preset(mode);
    let profile = load_profile(&opts.profile, mode)?;
    let manifest = load_manifest(project)?;
    let mut warnings = Vec::new();

    let duration_sec = opts.duration_sec.unwrap_or(preset.duration_sec);
    if !(duration_sec > 0.0 && duration_sec <= 600.0) {
        return Err(RcaError::Invalid(format!(
            "duration {duration_sec}s is out of range"
        )));
    }
    if !preset.duration_options.contains(&duration_sec) {
        warnings.push(format!(
            "{duration_sec}s is not one of the {} presets {:?}",
            mode.as_str(),
            preset.duration_options
        ));
    }
    if duration_sec < 15.0 {
        warnings
            .push("1Muse starts at 15s; check that your Muse plan accepts shorter videos".into());
    }

    let ratios: Vec<String> = opts
        .ratios
        .clone()
        .unwrap_or_else(|| preset.ratios.iter().map(|r| r.to_string()).collect());
    if ratios.is_empty() {
        return Err(RcaError::Invalid("at least one ratio is needed".into()));
    }
    for r in &ratios {
        if ratio_size(r).is_none() {
            let known: Vec<&str> = RATIOS.iter().map(|r| r.0).collect();
            return Err(RcaError::Invalid(format!(
                "unknown ratio {r}; use one of {known:?}"
            )));
        }
    }
    let language = opts
        .language
        .clone()
        .unwrap_or_else(|| profile.language.clone());

    let concepts: Vec<&Value> = dna["concepts"]
        .as_array()
        .map(|a| a.iter().collect())
        .unwrap_or_default();
    let selected: Vec<&Value> = match &opts.concept_ids {
        None => concepts.clone(),
        Some(ids) => {
            let mut out = Vec::new();
            for id in ids {
                match concepts.iter().find(|c| c["concept_id"] == id.as_str()) {
                    Some(c) => out.push(*c),
                    None => {
                        return Err(RcaError::Invalid(format!(
                            "concept \"{id}\" is not in creative_dna.json"
                        )))
                    }
                }
            }
            out
        }
    };
    let concept_ids: Vec<String> = selected
        .iter()
        .filter_map(|c| c["concept_id"].as_str().map(String::from))
        .collect();
    let used_patterns: HashSet<&str> = selected
        .iter()
        .flat_map(|c| str_list(c, "pattern_ids"))
        .collect();
    let patterns: Vec<&Value> = dna["patterns"]
        .as_array()
        .map(|a| {
            a.iter()
                .filter(|p| {
                    p["id"]
                        .as_str()
                        .is_some_and(|id| used_patterns.contains(id))
                })
                .collect()
        })
        .unwrap_or_default();

    let assets_text = if manifest.assets.is_empty() {
        if mode == Mode::AppAds {
            warnings
                .push("no assets yet (`rca assets`): every app ad brief will need assets".into());
        }
        "(chưa có asset nào)".to_string()
    } else {
        manifest
            .assets
            .iter()
            .map(|a| {
                let kind = serde_json::to_value(a.kind)
                    .ok()
                    .and_then(|v| v.as_str().map(String::from))
                    .unwrap_or_default();
                let desc = if a.description.is_empty() {
                    String::new()
                } else {
                    format!(": {}", a.description)
                };
                format!("- {} ({kind}){desc}", a.asset_id)
            })
            .collect::<Vec<_>>()
            .join("\n")
    };

    let request = BriefsRequest {
        mode,
        duration_sec,
        language,
        ratios,
        concept_ids,
        profile: profile.path.display().to_string(),
        profile_has_pricing: profile.has_pricing(),
    };
    let concepts_json = serde_json::to_string_pretty(&serde_json::json!({
        "concepts": selected,
        "patterns": patterns,
    }))?;
    let prompt = render(
        TEMPLATE_MUSE_BRIEFS,
        &[
            ("mode", mode.as_str()),
            ("duration_sec", &fmt_secs(duration_sec)),
            ("language", &request.language),
            ("ratios", &request.ratios.join(", ")),
            ("concept_count", &request.concept_ids.len().to_string()),
            ("concept_ids", &request.concept_ids.join(", ")),
            ("concepts", &concepts_json),
            ("profile", &serde_json::to_string_pretty(&profile.value)?),
            ("assets", &assets_text),
            ("structure_hint", &structure_hint(mode, duration_sec)),
            ("schema", SCHEMA_BRIEFS.trim()),
        ],
    );
    let prompt_file = "briefs_prompt.md".to_string();
    let path = project.join(&prompt_file);
    fs::write(&path, prompt).at(&path)?;
    write_json(&project.join("briefs_request.json"), &request)?;
    Ok(BriefsPrompt {
        prompt_file,
        request,
        warnings,
    })
}

fn fmt_secs(s: f64) -> String {
    if s.fract() == 0.0 {
        format!("{s:.0}")
    } else {
        format!("{s}")
    }
}

/// The plan's suggested 15 s structure, scaled to the chosen length.
fn structure_hint(mode: Mode, d: f64) -> String {
    match mode {
        Mode::AppAds => {
            let at = |f: f64| fmt_secs((d * f * 2.0).round() / 2.0);
            format!(
                " Gợi ý (không bắt buộc): 0–{} giây hook trực quan và lợi ích chính; {}–{} giây demo app thật; {}–{} giây USP/kết quả thực tế; {}–{} giây tên/logo app và CTA.",
                at(0.2), at(0.2), at(0.6), at(0.6), at(0.8), at(0.8), fmt_secs(d)
            )
        }
        Mode::Tiktok => " Gợi ý (không bắt buộc): hook trong 1–2 giây đầu, highlight/hành động satisfying ở giữa, cân nhắc kết thúc nối vòng về cảnh đầu (loop).".into(),
    }
}

pub fn check_briefs(project: &Path) -> Result<CheckReport> {
    let request: Option<BriefsRequest> = read_json(&project.join("briefs_request.json")).ok();
    let dna: Option<Value> = read_json(&project.join("creative_dna.json")).ok();
    let manifest = load_manifest(project)?;
    let context = match &request {
        Some(r) => format!(
            "Yêu cầu: mode \"{}\", {}s, ngôn ngữ \"{}\", tỷ lệ {}, concept {}. Asset hợp lệ: {}.",
            r.mode.as_str(),
            fmt_secs(r.duration_sec),
            r.language,
            r.ratios.join(", "),
            r.concept_ids.join(", "),
            asset_ids(&manifest)
        ),
        None => format!("Asset hợp lệ: {}.", asset_ids(&manifest)),
    };
    let spec = CheckSpec {
        dir: project,
        base: "briefs",
        subject: "Muse briefs",
        schema: SCHEMA_BRIEFS,
        fix_context: context,
    };
    check_document(&spec, |v| {
        brief_semantics(v, request.as_ref(), dna.as_ref(), &manifest)
    })
}

fn asset_ids(m: &AssetManifest) -> String {
    if m.assets.is_empty() {
        "(chưa có)".into()
    } else {
        m.assets
            .iter()
            .map(|a| a.asset_id.as_str())
            .collect::<Vec<_>>()
            .join(", ")
    }
}

/// Orientation or ratio words that must not appear in a prompt shared by
/// several ratios.
const RATIO_WORDS: &[&str] = &[
    "vertical",
    "horizontal",
    "portrait",
    "landscape",
    "9:16",
    "16:9",
    "1:1",
    "4:5",
    "video dọc",
    "video ngang",
];

/// Words that usually mean a price or offer the profile has to back up.
const OFFER_WORDS: &[&str] = &[
    "$",
    "€",
    "₫",
    "usd",
    "vnd",
    "% off",
    "discount",
    "free trial",
    "trial",
    "sale",
    "giảm giá",
    "miễn phí",
    "dùng thử",
    "khuyến mãi",
    "ưu đãi",
];

fn brief_semantics(
    v: &Value,
    request: Option<&BriefsRequest>,
    dna: Option<&Value>,
    manifest: &AssetManifest,
) -> Findings {
    let mut f = Findings::default();
    let duration = request
        .map(|r| r.duration_sec)
        .or_else(|| v["duration_sec"].as_f64())
        .unwrap_or(0.0);

    if let Some(r) = request {
        if v["mode"].as_str().is_some_and(|m| m != r.mode.as_str()) {
            f.error("$.mode", format!("must be \"{}\"", r.mode.as_str()));
        }
        if v["language"].as_str().is_some_and(|l| l != r.language) {
            f.error("$.language", format!("must be \"{}\"", r.language));
        }
        if v["duration_sec"]
            .as_f64()
            .is_some_and(|d| (d - r.duration_sec).abs() > TOLERANCE)
        {
            f.error(
                "$.duration_sec",
                format!("must be {}", fmt_secs(r.duration_sec)),
            );
        }
    }

    let dna_refs: Option<HashSet<&str>> =
        dna.map(|d| str_list(d, "reference_ids").into_iter().collect());
    let dna_patterns: Option<HashSet<&str>> = dna.map(|d| {
        d["patterns"]
            .as_array()
            .map(|a| a.iter().filter_map(|p| p["id"].as_str()).collect())
            .unwrap_or_default()
    });
    let dna_concepts: Option<HashSet<&str>> = dna.map(|d| {
        d["concepts"]
            .as_array()
            .map(|a| a.iter().filter_map(|c| c["concept_id"].as_str()).collect())
            .unwrap_or_default()
    });

    let empty = Vec::new();
    let briefs = v["briefs"].as_array().unwrap_or(&empty);
    let mut seen = HashSet::new();
    for (i, b) in briefs.iter().enumerate() {
        let path = format!("$.briefs[{i}]");
        let concept = b["concept_id"].as_str().unwrap_or("");
        if !seen.insert(concept) {
            f.error(
                format!("{path}.concept_id"),
                format!("concept \"{concept}\" has more than one brief"),
            );
        }
        if let Some(r) = request {
            if !r.concept_ids.iter().any(|c| c == concept) {
                f.error(
                    format!("{path}.concept_id"),
                    format!(
                        "\"{concept}\" was not requested ({})",
                        r.concept_ids.join(", ")
                    ),
                );
            }
        } else if let Some(known) = &dna_concepts {
            if !known.contains(concept) {
                f.error(
                    format!("{path}.concept_id"),
                    format!("\"{concept}\" is not in creative_dna.json"),
                );
            }
        }
        if let Some(known) = &dna_refs {
            for r in str_list(b, "reference_ids") {
                if !known.contains(r) {
                    f.error(
                        format!("{path}.reference_ids"),
                        format!("unknown reference id \"{r}\""),
                    );
                }
            }
        }
        if let Some(known) = &dna_patterns {
            for p in str_list(b, "pattern_ids") {
                if !known.contains(p) {
                    f.error(
                        format!("{path}.pattern_ids"),
                        format!("unknown pattern id \"{p}\""),
                    );
                }
            }
        }

        // Assets: listed IDs must exist; scenes may only use listed IDs.
        let listed: Vec<&str> = str_list(b, "asset_ids");
        for a in &listed {
            if manifest.get(a).is_none() {
                f.error(
                    format!("{path}.asset_ids"),
                    format!("unknown asset id \"{a}\""),
                );
            }
        }
        let missing = str_list(b, "missing_assets");
        let status = b["status"].as_str().unwrap_or("");
        if status == "ready" && !missing.is_empty() {
            f.error(
                format!("{path}.status"),
                "\"ready\" but missing_assets is not empty; use \"needs_assets\"",
            );
        }
        if status == "needs_assets" && missing.is_empty() {
            f.warn(
                format!("{path}.missing_assets"),
                "status is needs_assets but nothing is listed as missing",
            );
        }

        // Storyboard: contiguous from 0 to the requested duration.
        let scenes = b["storyboard"].as_array().unwrap_or(&empty);
        let mut cursor = 0.0;
        let mut demo_with_footage = false;
        let mut has_demo = false;
        let mut has_cta = false;
        let mut has_fallback = false;
        for (j, s) in scenes.iter().enumerate() {
            let spath = format!("{path}.storyboard[{j}]");
            let (Some(start), Some(end)) = (s["start_sec"].as_f64(), s["end_sec"].as_f64()) else {
                continue;
            };
            if start >= end {
                f.error(
                    &spath,
                    format!("start_sec {start} must be before end_sec {end}"),
                );
            }
            if (start - cursor).abs() > TOLERANCE {
                let what = if start > cursor { "gap" } else { "overlap" };
                f.error(
                    format!("{spath}.start_sec"),
                    format!("{what}: starts at {start}s, previous part ends at {cursor}s"),
                );
            }
            cursor = end;
            let role = s["role"].as_str().unwrap_or("");
            has_cta |= role == "cta";
            if let Some(a) = s["asset_id"].as_str() {
                match manifest.get(a) {
                    None => f.error(
                        format!("{spath}.asset_id"),
                        format!("unknown asset id \"{a}\""),
                    ),
                    Some(asset) => {
                        if !listed.contains(&a) {
                            f.warn(
                                format!("{spath}.asset_id"),
                                format!("\"{a}\" is used but not in asset_ids"),
                            );
                        }
                        if role == "demo" && asset.kind.is_app_footage() {
                            demo_with_footage = true;
                        }
                    }
                }
            }
            if let Some(fb) = s["fallback_asset_id"].as_str() {
                has_fallback = true;
                if s["asset_id"].is_string() {
                    f.warn(
                        format!("{spath}.fallback_asset_id"),
                        "the scene already has an asset_id; a fallback is only for scenes waiting on footage",
                    );
                }
                if manifest.get(fb).is_none() {
                    f.error(
                        format!("{spath}.fallback_asset_id"),
                        format!("unknown asset id \"{fb}\""),
                    );
                } else if !listed.contains(&fb) {
                    f.warn(
                        format!("{spath}.fallback_asset_id"),
                        format!(
                            "\"{fb}\" is used but not in asset_ids, so it will not be attached"
                        ),
                    );
                }
            }
            has_demo |= role == "demo";
        }
        if status == "needs_assets" && !has_fallback {
            f.warn(
                format!("{path}.storyboard"),
                "needs_assets but no scene has a fallback_asset_id; add stand-ins so Muse can make a first version now",
            );
        }
        if !scenes.is_empty() && duration > 0.0 && (cursor - duration).abs() > TOLERANCE {
            f.error(
                format!("{path}.storyboard"),
                format!(
                    "ends at {cursor}s but the video must last {}s",
                    fmt_secs(duration)
                ),
            );
        }

        let mode = request
            .map(|r| r.mode)
            .or_else(|| serde_json::from_value(v["mode"].clone()).ok());
        if mode == Some(Mode::AppAds) {
            if !has_demo {
                f.warn(
                    format!("{path}.storyboard"),
                    "no demo scene showing the app",
                );
            }
            if status == "ready" && has_demo && !demo_with_footage {
                f.error(format!("{path}.status"), "\"ready\" but no demo scene uses a real screenshot or screen recording; attach one or use \"needs_assets\"");
            }
            if !has_cta {
                f.warn(format!("{path}.storyboard"), "no cta scene");
            }
        }

        if let Some(r) = request {
            let noted: HashSet<&str> = b["ratio_notes"]
                .as_array()
                .map(|a| a.iter().filter_map(|n| n["ratio"].as_str()).collect())
                .unwrap_or_default();
            for ratio in &r.ratios {
                if !noted.contains(ratio.as_str()) {
                    f.warn(
                        format!("{path}.ratio_notes"),
                        format!("no layout note for {ratio}"),
                    );
                }
            }
            if !r.profile_has_pricing {
                let mut text = String::new();
                for key in ["prompt_en", "prompt_vi", "cta", "hook"] {
                    text.push_str(&b[key].as_str().unwrap_or("").to_lowercase());
                    text.push('\n');
                }
                for s in scenes {
                    for key in ["on_screen_text", "voiceover", "visual"] {
                        text.push_str(&s[key].as_str().unwrap_or("").to_lowercase());
                        text.push('\n');
                    }
                }
                let hits: Vec<&str> = OFFER_WORDS
                    .iter()
                    .copied()
                    .filter(|w| text.contains(w))
                    .collect();
                if !hits.is_empty() {
                    f.warn(path.clone(), format!("mentions {hits:?} but the profile states no pricing: check the offer is real"));
                }
            }
            // One prompt is reused for every ratio and the export appends
            // the format, so a ratio named in the prompt contradicts it.
            if r.ratios.len() > 1 {
                for key in ["prompt_en", "prompt_vi"] {
                    let text = b[key].as_str().unwrap_or("").to_lowercase();
                    let hits: Vec<&str> = RATIO_WORDS
                        .iter()
                        .copied()
                        .filter(|w| text.contains(w))
                        .collect();
                    if !hits.is_empty() {
                        f.warn(
                            format!("{path}.{key}"),
                            format!("mentions {hits:?}; the same prompt is exported for {} and each gets its own format line, so leave orientation and ratio out", r.ratios.join(", ")),
                        );
                    }
                }
            }
        }
    }
    if let Some(r) = request {
        for c in &r.concept_ids {
            if !seen.contains(c.as_str()) {
                f.error(
                    "$.briefs",
                    format!("no brief for requested concept \"{c}\""),
                );
            }
        }
    }
    f
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hint_scales_with_duration() {
        let h = structure_hint(Mode::AppAds, 15.0);
        assert!(
            h.contains("0–3 giây") && h.contains("3–9 giây") && h.contains("12–15 giây"),
            "{h}"
        );
        let h = structure_hint(Mode::AppAds, 30.0);
        assert!(h.contains("0–6 giây") && h.contains("24–30 giây"), "{h}");
    }

    #[test]
    fn ratios() {
        assert_eq!(ratio_size("9:16"), Some((1080, 1920)));
        assert_eq!(ratio_size("2:1"), None);
    }
}
