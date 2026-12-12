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
use crate::export::CHARACTER_FORM_FIELDS;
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
    /// Each brief tells a short story with AI-generated scenes and
    /// fictional characters around the real app footage.
    #[serde(default)]
    pub ai_story: bool,
    /// No voiceover: on-screen text and music only.
    #[serde(default)]
    pub no_voiceover: bool,
}

#[derive(Default, Clone, Debug)]
pub struct BriefsOptions {
    pub profile: PathBuf,
    pub duration_sec: Option<f64>,
    pub ratios: Option<Vec<String>>,
    pub language: Option<String>,
    pub concept_ids: Option<Vec<String>>,
    pub ai_story: bool,
    pub no_voiceover: bool,
}

/// Story briefs: fewest AI scenes per brief, most fictional characters per
/// batch, longest scene.
const MIN_AI_SCENES: usize = 2;
const MAX_CHARACTERS: usize = 3;
const MAX_SCENE_SEC: f64 = 4.0;

/// Enough cuts to feel like a story: one every three seconds, at least five.
pub fn min_scenes(duration_sec: f64) -> usize {
    ((duration_sec / 3.0).round() as usize).max(5)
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
        ai_story: opts.ai_story,
        no_voiceover: opts.no_voiceover,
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
            ("extra_rules", &extra_rules(&request)),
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

/// Rules added to Template C for story briefs and for briefs without voice.
fn extra_rules(r: &BriefsRequest) -> String {
    let mut out = String::new();
    let mut n = 9;
    if r.ai_story {
        out.push_str(&format!(
            "{n}. Kịch bản tình huống có cảnh AI (bắt buộc):\n\
             - Mỗi brief có \"scenario\": \"setting\" (nơi chốn, thời điểm, ánh sáng, không khí) và \"situation\" (một khoảnh khắc đời thường quen thuộc với người dùng mục tiêu trong profile: cảm xúc/vấn đề → khám phá app → kết quả và phản ứng). Mỗi concept một tình huống khác nhau, câu chuyện hiểu được không cần lời.\n\
             - Mỗi cảnh ghi \"source\": \"ai\" (người và bối cảnh do Muse tạo bằng AI), \"app\" (asset thật của app) hoặc \"graphic\" (đồ hoạ, end card). Mỗi brief có ít nhất {MIN_AI_SCENES} cảnh \"ai\" và vẫn có cảnh demo \"app\" dùng asset thật.\n\
             - Cảnh \"ai\": \"visual\" mô tả đủ để tạo video: bối cảnh, hành động, biểu cảm, ánh sáng, góc máy. Không vẽ UI app trong cảnh AI: nếu màn hình điện thoại lộ ra thì quay mặt sau, làm mờ, cắt sang cảnh \"app\", hoặc ghép đúng asset thật vào màn hình (khi đó ghi \"asset_id\").\n\
             - Nhân vật: khai báo trong \"characters\" ở cấp gốc, dùng chung cho mọi brief: \"character_id\" (tên ngắn không dấu), \"role\", \"description\" (nhân vật hư cấu, người trưởng thành 18+: giới tính, độ tuổi, dáng người, khuôn mặt, kiểu tóc và màu tóc, màu mắt, làn da, khí chất; đủ chi tiết để tạo ảnh gốc). Nhân vật phải thu hút như một KOC/creator trẻ (trông 19–22 tuổi nhưng luôn ghi rõ tuổi trưởng thành, không bao giờ là tuổi teen dưới 18), xinh tự nhiên, trang điểm nhẹ, tóc được tạo kiểu; nhưng vẫn là người thật: tránh \"mắt to tròn\", \"da hoàn hảo\", \"xinh như búp bê\", và thêm 1–2 nét riêng (nốt ruồi duyên, răng khểnh...) để mặt thật và dễ giữ nhất quán. \"wardrobe\" (thời trang Gen Z theo xu hướng, hợp đối tượng app: crop top, áo trễ vai, quần short/biker short, sneaker... được; không đồ lót, đồ bơi hay tạo dáng gợi cảm). Chọn nhân vật hợp với tình huống và đối tượng của app, không giống người nổi tiếng hay người thật nào. Tối đa {MAX_CHARACTERS} nhân vật cho cả lô. Cảnh có người ghi \"character_ids\".\n\
             - Mỗi nhân vật có thêm \"form\" (tiếng Anh), điền đủ mọi ô; phần mềm ghép thành form tạo ảnh gốc. Tả như đang nhìn một người thật cụ thể, không tả kiểu \"xinh đẹp hoàn hảo\": \"age\" (số, từ 18), \"face_shape\" (tỷ lệ mặt, gò má, hàm, cằm), \"eyes\" (dáng, mí, khoảng cách, màu), \"eyebrows\", \"nose\" (sống, đầu, cánh mũi), \"lips\", \"skin\" (tông da, chỗ không đều), \"hair\" (màu, độ dài, ngôi, mái), \"marks\" (đúng 1 nét riêng, ghi rõ vị trí), \"makeup\", \"body\"; và cho bức ảnh: \"moment\", \"pose\" (đứng thẳng, mặt và người hướng vào máy, tay để đơn giản), \"expression\" (cười nhẹ, nhìn vào ống kính), \"setting\" (nơi thật, đơn giản, gần như không có đồ vật), \"lighting\" (ánh sáng ngày dịu, phẳng). Đây là ảnh gốc để nhận diện: hành động và đạo cụ để dành cho cảnh video; nét không hoàn hảo chỉ ghi nhẹ, mỗi phần tối đa một nét.\n\
             - prompt_en gọi nhân vật bằng character_id; phần mềm tự thêm dòng yêu cầu giữ đúng nhân vật theo bảng nhận diện.\n\
             - Đủ phân cảnh: ít nhất {} cảnh, mỗi cảnh không quá {} giây.\n",
            min_scenes(r.duration_sec),
            fmt_secs(MAX_SCENE_SEC)
        ));
        n += 1;
    }
    if r.no_voiceover {
        out.push_str(&format!(
            "{n}. Không lời: \"voiceover\" của mọi cảnh và \"voice\" để null. Câu chuyện kể bằng hình, chữ trên màn hình (ngắn, đọc kịp trong thời lượng cảnh) và nhạc; \"music\" mô tả nhạc theo nhịp từng đoạn.\n"
        ));
    }
    out
}

pub fn check_briefs(project: &Path) -> Result<CheckReport> {
    let request: Option<BriefsRequest> = read_json(&project.join("briefs_request.json")).ok();
    let dna: Option<Value> = read_json(&project.join("creative_dna.json")).ok();
    let manifest = load_manifest(project)?;
    let context = match &request {
        Some(r) => format!(
            "Yêu cầu: mode \"{}\", {}s, ngôn ngữ \"{}\", tỷ lệ {}, concept {}. Asset hợp lệ: {}.{}{}",
            r.mode.as_str(),
            fmt_secs(r.duration_sec),
            r.language,
            r.ratios.join(", "),
            r.concept_ids.join(", "),
            asset_ids(&manifest),
            if r.ai_story {
                format!(" Brief kể chuyện: mỗi brief cần \"scenario\", mỗi cảnh cần \"source\", ít nhất {MIN_AI_SCENES} cảnh \"ai\", nhân vật khai báo trong \"characters\".")
            } else {
                String::new()
            },
            if r.no_voiceover {
                " Không lời: voiceover và voice để null."
            } else {
                ""
            }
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

/// Beauty-ad wording that image models turn into a retouched, doll-like face.
const IDEALISED_WORDS: &[&str] = &[
    "perfect",
    "flawless",
    "porcelain",
    "doll",
    "glossy",
    "glowing",
    "radiant",
    "stunning",
    "gorgeous",
    "beautiful",
    "big eyes",
    "large eyes",
    "large round",
    "big round",
    "sparkling",
    "studio",
    "bokeh",
    "cinematic",
    "8k",
    "masterpiece",
];
/// Acting and effect words that make live-action AI shots look generated:
/// Muse plays them as meme faces, mirrored poses and floating sparkles.
/// Anime-style scenes are exempt, since exaggeration is part of that style.
const OVERACTED_WORDS: &[&str] = &[
    "mock horror",
    "horrified",
    "gasp",
    "scream",
    "squeal",
    "shriek",
    "dramatic",
    "pout",
    "jaw drop",
    "doubles over",
    "jumps for joy",
    "comic zoom",
    "speed lines",
    "sparkle",
    "confetti",
    "light sticks",
    "in unison",
    "at the same time",
    "heroic",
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

    let ai_story = request.is_some_and(|r| r.ai_story);
    let no_voiceover = request.is_some_and(|r| r.no_voiceover);
    let characters: Vec<&str> = v["characters"]
        .as_array()
        .map(|a| {
            a.iter()
                .filter_map(|c| c["character_id"].as_str())
                .collect()
        })
        .unwrap_or_default();
    let mut unique = HashSet::new();
    for c in &characters {
        if !unique.insert(*c) {
            f.error(
                "$.characters",
                format!("character \"{c}\" is declared twice"),
            );
        }
    }
    if characters.len() > MAX_CHARACTERS {
        f.warn(
            "$.characters",
            format!(
                "{} characters; keep to {MAX_CHARACTERS} so each stays consistent across videos",
                characters.len()
            ),
        );
    }
    for (i, c) in v["characters"].as_array().into_iter().flatten().enumerate() {
        let path = format!("$.characters[{i}].form");
        if c["form"].is_null() {
            if ai_story {
                f.warn(
                    path,
                    "no \"form\"; fill it in, or the original photo comes out generic",
                );
            }
            continue;
        }
        for key in CHARACTER_FORM_FIELDS {
            let text = c["form"][*key].as_str().unwrap_or("").to_lowercase();
            let hits: Vec<&str> = IDEALISED_WORDS
                .iter()
                .copied()
                .filter(|w| text.contains(w))
                .collect();
            if !hits.is_empty() {
                f.warn(
                    format!("{path}.{key}"),
                    format!(
                        "\"{}\" makes the photo look AI-generated; describe what is really seen",
                        hits.join("\", \"")
                    ),
                );
            }
        }
    }
    let mut used_characters: HashSet<&str> = HashSet::new();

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
        let mut ai_scenes = 0;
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
            let source = s["source"].as_str();
            if source == Some("ai") {
                ai_scenes += 1;
                let text = format!(
                    "{} {}",
                    s["visual"].as_str().unwrap_or(""),
                    s["camera"].as_str().unwrap_or("")
                )
                .to_lowercase();
                if !text.contains("anime") {
                    let hits: Vec<&str> = OVERACTED_WORDS
                        .iter()
                        .copied()
                        .filter(|w| text.contains(w))
                        .collect();
                    if !hits.is_empty() {
                        f.warn(
                            format!("{spath}.visual"),
                            format!(
                                "\"{}\" makes a live-action shot look AI-generated; describe small, natural actions as filmed on a phone",
                                hits.join("\", \"")
                            ),
                        );
                    }
                }
            }
            if ai_story {
                if source.is_none() {
                    f.error(
                        format!("{spath}.source"),
                        "story briefs need \"source\" (ai, app or graphic) on every scene",
                    );
                }
                if end - start > MAX_SCENE_SEC + TOLERANCE {
                    f.warn(
                        &spath,
                        format!(
                            "{}s scene; keep scenes to {}s or less",
                            fmt_secs(end - start),
                            fmt_secs(MAX_SCENE_SEC)
                        ),
                    );
                }
            }
            for c in str_list(s, "character_ids") {
                if characters.contains(&c) {
                    used_characters.insert(c);
                } else {
                    f.error(
                        format!("{spath}.character_ids"),
                        format!("unknown character \"{c}\"; declare it in $.characters"),
                    );
                }
            }
            if no_voiceover
                && s["voiceover"]
                    .as_str()
                    .is_some_and(|t| !t.trim().is_empty())
            {
                f.error(
                    format!("{spath}.voiceover"),
                    "no voiceover was requested; use null and put the words on screen",
                );
            }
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
        if ai_story {
            if !b["scenario"].is_object() {
                f.error(
                    format!("{path}.scenario"),
                    "story briefs need a scenario (setting and situation)",
                );
            }
            if ai_scenes < MIN_AI_SCENES {
                f.error(
                    format!("{path}.storyboard"),
                    format!("{ai_scenes} AI scene(s); a story brief needs at least {MIN_AI_SCENES} with \"source\": \"ai\""),
                );
            }
            let want = min_scenes(duration);
            if duration > 0.0 && scenes.len() < want {
                f.warn(
                    format!("{path}.storyboard"),
                    format!(
                        "{} scenes; a story this long needs at least {want}",
                        scenes.len()
                    ),
                );
            }
        }
        if no_voiceover && b["voice"].as_str().is_some_and(|t| !t.trim().is_empty()) {
            f.error(
                format!("{path}.voice"),
                "no voiceover was requested; use null",
            );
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
    for c in &characters {
        if !used_characters.contains(c) {
            f.warn(
                "$.characters",
                format!("character \"{c}\" is not used in any scene"),
            );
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
    fn overacted_live_action_warns_but_anime_does_not() {
        let scene = |visual: &str| {
            serde_json::json!({
                "start_sec": 0, "end_sec": 2, "role": "hook", "source": "ai",
                "character_ids": [], "visual": visual, "camera": null,
                "on_screen_text": "x", "voiceover": null, "asset_id": null
            })
        };
        let briefs = |visual: &str| {
            serde_json::json!({ "characters": [], "briefs": [{ "concept_id": "c1", "storyboard": [scene(visual)] }] })
        };
        let warned = |visual: &str| {
            brief_semantics(&briefs(visual), None, None, &AssetManifest::default())
                .warnings
                .iter()
                .any(|w| w.message.contains("live-action shot"))
        };
        assert!(warned("She gasps in mock horror"));
        assert!(!warned("She raises an eyebrow and laughs"));
        assert!(!warned("Anime-style: her eyes sparkle in a heroic pose"));
    }

    #[test]
    fn ratios() {
        assert_eq!(ratio_size("9:16"), Some((1080, 1920)));
        assert_eq!(ratio_size("2:1"), None);
    }
}
