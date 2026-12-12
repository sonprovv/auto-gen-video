//! Stage 5 of the plan: expand each brief into one creative per ratio and
//! write the Muse package (JSON, CSV, TXT, Markdown, optional asset copies).
//! Nothing is sent anywhere.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::assets::{load_manifest, slug, AssetManifest};
use crate::briefs::{check_briefs, ratio_size, BriefsRequest};
use crate::check::str_list;
use crate::error::{IoContext, RcaError, Result};
use crate::preprocess::{read_json, write_json};
use crate::prompt::{render, TEMPLATE_CHARACTER_PHOTO, TEMPLATE_CHARACTER_SHEET};

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct ExportSummary {
    pub dir: String,
    pub creatives: usize,
    pub ready: usize,
    pub needs_assets: usize,
    pub needs_review: usize,
    pub copied_assets: usize,
    pub warnings: Vec<String>,
}

pub fn export(project: &Path, copy_assets: bool) -> Result<ExportSummary> {
    let report = check_briefs(project)?;
    if !report.status.is_usable() {
        return Err(RcaError::Invalid(
            "briefs.json is missing or invalid; run `rca briefs` and `rca check` first".into(),
        ));
    }
    let request: BriefsRequest = read_json(&project.join("briefs_request.json")).map_err(|_| {
        RcaError::Invalid("briefs_request.json is missing; run `rca briefs` again".into())
    })?;
    let briefs: Value = read_json(&project.join("briefs.json"))?;
    let manifest = load_manifest(project)?;
    let characters: Vec<Value> = briefs["characters"].as_array().cloned().unwrap_or_default();

    let out = project.join("export");
    let creatives_dir = out.join("creatives");
    if creatives_dir.exists() {
        fs::remove_dir_all(&creatives_dir).at(&creatives_dir)?;
    }
    fs::create_dir_all(&creatives_dir).at(&creatives_dir)?;

    let mut summary = ExportSummary {
        dir: out.display().to_string(),
        ..Default::default()
    };
    let mut creatives = Vec::new();
    let empty = Vec::new();
    for brief in briefs["briefs"].as_array().unwrap_or(&empty) {
        for ratio in &request.ratios {
            let creative = expand(brief, ratio, &request, &manifest, &characters);
            let id = creative["creative_id"]
                .as_str()
                .unwrap_or_default()
                .to_string();
            let dir = creatives_dir.join(&id);
            fs::create_dir_all(&dir).at(&dir)?;
            let prompt_path = dir.join("prompt.txt");
            fs::write(
                &prompt_path,
                creative["prompt"].as_str().unwrap_or_default(),
            )
            .at(&prompt_path)?;
            write_json(&dir.join("storyboard.json"), &creative["storyboard"])?;
            let md_path = dir.join("brief.md");
            fs::write(&md_path, brief_markdown(brief, &creative)).at(&md_path)?;
            match creative["status"].as_str() {
                Some("ready") => summary.ready += 1,
                Some("needs_assets") => summary.needs_assets += 1,
                _ => summary.needs_review += 1,
            }
            creatives.push(creative);
        }
    }
    summary.creatives = creatives.len();

    if copy_assets {
        let assets_dir = out.join("assets");
        fs::create_dir_all(&assets_dir).at(&assets_dir)?;
        let mut used: Vec<&str> = creatives
            .iter()
            .flat_map(|c| str_list(c, "asset_ids"))
            .collect();
        used.sort_unstable();
        used.dedup();
        for id in used {
            let Some(asset) = manifest.get(id) else {
                continue;
            };
            let src = PathBuf::from(&asset.file);
            let ext = src
                .extension()
                .map(|e| e.to_string_lossy().into_owned())
                .unwrap_or_default();
            let dest = assets_dir.join(format!("{}.{ext}", asset.asset_id));
            match fs::copy(&src, &dest) {
                Ok(_) => summary.copied_assets += 1,
                Err(e) => summary.warnings.push(format!(
                    "could not copy asset {id} from {}: {e}",
                    src.display()
                )),
            }
        }
    }

    let project_id = project
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "project".into());
    let created = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    write_json(
        &out.join("muse_input.json"),
        &json!({
            "schema_version": "1.0",
            "project_id": project_id,
            "mode": request.mode,
            "generated_unix": created,
            "note": "Internal export format, not a Muse API schema. Submit each prompt by hand.",
            "creatives": creatives,
        }),
    )?;
    let csv_path = out.join("prompts.csv");
    fs::write(&csv_path, prompts_csv(&creatives)).at(&csv_path)?;
    let txt_path = out.join("prompts.txt");
    fs::write(&txt_path, prompts_txt(&creatives)).at(&txt_path)?;
    let chars_path = out.join("muse_characters.md");
    if characters.is_empty() {
        if chars_path.exists() {
            fs::remove_file(&chars_path).at(&chars_path)?;
        }
    } else {
        fs::write(&chars_path, muse_characters(&project_id, &characters)).at(&chars_path)?;
    }
    let batch_path = out.join("muse_batch.md");
    fs::write(
        &batch_path,
        muse_batch(
            &project_id,
            &creatives,
            &manifest,
            copy_assets,
            !characters.is_empty(),
        ),
    )
    .at(&batch_path)?;
    write_json(&out.join("report.json"), &summary)?;
    Ok(summary)
}

fn expand(
    brief: &Value,
    ratio: &str,
    request: &BriefsRequest,
    manifest: &AssetManifest,
    characters: &[Value],
) -> Value {
    let concept = brief["concept_id"].as_str().unwrap_or("concept");
    let creative_id = format!("{}_{}", slug(concept), ratio.replace(':', "x"));
    let (w, h) = ratio_size(ratio).unwrap_or((1080, 1920));
    let note = brief["ratio_notes"]
        .as_array()
        .and_then(|a| a.iter().find(|n| n["ratio"] == ratio))
        .and_then(|n| n["notes"].as_str())
        .unwrap_or("Keep text and key UI inside the safe area.");
    let asset_ids = str_list(brief, "asset_ids");
    let attachments: Vec<String> = asset_ids
        .iter()
        .filter_map(|id| manifest.get(id))
        .map(|a| {
            let name = Path::new(&a.file)
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            format!("{} ({name})", a.asset_id)
        })
        .collect();
    let orientation = match ratio {
        "9:16" | "4:5" => "vertical",
        "16:9" => "horizontal",
        _ => "square",
    };
    let mut prompt = format!(
        "{}\n\nFormat: {ratio} {orientation}, {w}x{h}, {} seconds.\nLayout for {ratio}: {note}",
        brief["prompt_en"].as_str().unwrap_or("").trim(),
        fmt_secs(request.duration_sec)
    );
    if !attachments.is_empty() {
        prompt.push_str(&format!("\nAttached assets: {}.", attachments.join(", ")));
    }
    let stand_ins = fallback_lines(brief);
    if !stand_ins.is_empty() {
        prompt.push_str(&format!(
            "\nFootage not filmed yet, use these attached stand-ins for now: {}.",
            stand_ins.join("; ")
        ));
    }
    let cast = brief_characters(brief, characters);
    if !cast.is_empty() {
        let names: Vec<String> = cast
            .iter()
            .map(|c| {
                format!(
                    "{} ({})",
                    c["character_id"].as_str().unwrap_or(""),
                    c["role"].as_str().unwrap_or("")
                )
            })
            .collect();
        prompt.push_str(&format!(
            "\nCharacters (fictional, generated): {}. Use the character sheet made earlier in this chat for each one and keep the same face, hair, body and outfit in every shot; never show anyone else as them.",
            names.join(", ")
        ));
    }
    if request.no_voiceover {
        prompt.push_str("\nNo voiceover and no spoken lines: tell the story with visuals, the on-screen text above and music only.");
    }
    if let Some(neg) = brief["negative_prompt"]
        .as_str()
        .filter(|s| !s.trim().is_empty())
    {
        prompt.push_str(&format!("\nAvoid: {}", neg.trim()));
    }

    json!({
        "creative_id": creative_id,
        "concept_id": concept,
        "title": brief["title"],
        "reference_ids": brief["reference_ids"],
        "pattern_ids": brief["pattern_ids"],
        "duration_sec": request.duration_sec,
        "aspect_ratio": ratio,
        "resolution": format!("{w}x{h}"),
        "language": request.language,
        "asset_ids": asset_ids,
        "scenario": brief["scenario"],
        "characters": cast,
        "storyboard": brief["storyboard"],
        "prompt": prompt,
        "prompt_vi": brief["prompt_vi"],
        "negative_prompt": brief["negative_prompt"],
        "acceptance_criteria": brief["acceptance_criteria"],
        "missing_assets": brief["missing_assets"],
        "status": brief["status"],
    })
}

/// The declared characters that appear in this brief's scenes, in order of
/// first appearance.
fn brief_characters(brief: &Value, characters: &[Value]) -> Vec<Value> {
    let mut ids: Vec<&str> = Vec::new();
    for s in brief["storyboard"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or(&[])
    {
        for c in str_list(s, "character_ids") {
            if !ids.contains(&c) {
                ids.push(c);
            }
        }
    }
    ids.iter()
        .filter_map(|id| {
            characters
                .iter()
                .find(|c| c["character_id"] == *id)
                .cloned()
        })
        .collect()
}

/// Fields of a character's "form" that fill the original photo prompt.
pub(crate) const CHARACTER_FORM_FIELDS: &[&str] = &[
    "face_shape",
    "eyes",
    "eyebrows",
    "nose",
    "lips",
    "skin",
    "hair",
    "marks",
    "makeup",
    "body",
    "moment",
    "pose",
    "expression",
    "setting",
    "lighting",
];

/// The complete original-photo form for one character, as JSON text in the
/// template's own order. A character without a "form" (older briefs) points
/// each field at its free-text description.
fn character_photo(c: &Value) -> String {
    // Values sit inside JSON strings, so escape them and drop the quotes.
    let escaped = |s: &str| {
        let q = Value::from(s.trim()).to_string();
        q[1..q.len() - 1].to_string()
    };
    let form = &c["form"];
    let description = c["description"].as_str().unwrap_or("");
    let mut vars: Vec<(&str, String)> = CHARACTER_FORM_FIELDS
        .iter()
        .map(|k| match (form[*k].as_str(), *k) {
            (Some(v), _) => (*k, escaped(v)),
            (None, "moment" | "pose" | "expression" | "setting" | "lighting") => (
                *k,
                "natural and unposed, in soft daylight at home".to_string(),
            ),
            (None, _) => (*k, escaped(&format!("as described here: {description}"))),
        })
        .collect();
    vars.push(("id", escaped(c["character_id"].as_str().unwrap_or(""))));
    vars.push((
        "age",
        form["age"]
            .as_u64()
            .map_or_else(|| "18 or older, as described".into(), |a| a.to_string()),
    ));
    vars.push(("wardrobe", escaped(c["wardrobe"].as_str().unwrap_or(""))));
    let vars: Vec<(&str, &str)> = vars.iter().map(|(k, v)| (*k, v.as_str())).collect();
    render(&TEMPLATE_CHARACTER_PHOTO.replace("\r\n", "\n"), &vars)
        .trim_end()
        .to_string()
}

/// Step-by-step messages that make each fictional character in Muse before
/// the videos: an original photo, then the identity reference chart.
fn muse_characters(project_id: &str, characters: &[Value]) -> String {
    // Verbatim, so "positive" stays first as in the user's own prompt.
    let sheet = TEMPLATE_CHARACTER_SHEET.replace("\r\n", "\n");
    let sheet = sheet.trim_end();
    let mut out = format!(
        "# Muse characters: {project_id}, {n}\n\n\
         Send these in the same Muse chat BEFORE muse_batch.md, one message at a time, and check each result before the next: \
         step A makes the character's original photo, step B turns it into an identity reference chart that every video then reuses. \
         All characters are fictional adults; redo a photo if it looks like a real or famous person.\n",
        n = characters.len()
    );
    for (i, c) in characters.iter().enumerate() {
        let id = c["character_id"].as_str().unwrap_or("");
        out.push_str(&format!(
            "\n## {}/{} · {id} · {}\n\n### A. Original photo\n\n---\n\n\
             Make one photo of {id} by following this form exactly. Every field counts. Return only the photo; it is the reference for {id} from now on.\n\n```json\n{photo}\n```\n\n---\n\n### B. Identity reference chart\n\n---\n\n\
             Using the photo of {id} you just made as the attached original character image, follow this prompt exactly and call the result \"{id} character sheet\". The full outfit, for the full-body views, is {wardrobe}:\n\n```json\n{sheet}\n```\n\n---\n",
            i + 1,
            characters.len(),
            c["role"].as_str().unwrap_or(""),
            photo = character_photo(c),
            wardrobe = c["wardrobe"].as_str().unwrap_or("").trim().trim_end_matches('.'),
        ));
    }
    out
}

/// "0–4s: screenshot_store_1" for each scene waiting on footage that names
/// a stand-in asset.
fn fallback_lines(brief: &Value) -> Vec<String> {
    brief["storyboard"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or(&[])
        .iter()
        .filter(|s| s["asset_id"].is_null())
        .filter_map(|s| {
            s["fallback_asset_id"]
                .as_str()
                .map(|fb| format!("{}–{}s: {fb}", secs(&s["start_sec"]), secs(&s["end_sec"])))
        })
        .collect()
}

/// One message asking Muse for every creative in order, with the list of
/// files to attach once. Saves pasting each prompt separately.
fn muse_batch(
    project_id: &str,
    creatives: &[Value],
    manifest: &AssetManifest,
    copied: bool,
    has_characters: bool,
) -> String {
    let mut used: Vec<&str> = creatives
        .iter()
        .flat_map(|c| str_list(c, "asset_ids"))
        .collect();
    used.sort_unstable();
    used.dedup();
    let files: Vec<String> = used
        .iter()
        .filter_map(|id| manifest.get(id))
        .map(|a| {
            let original = Path::new(&a.file);
            let ext = original
                .extension()
                .map(|e| e.to_string_lossy().into_owned())
                .unwrap_or_default();
            let name = if copied {
                format!("assets/{}.{ext}", a.asset_id)
            } else {
                a.file.clone()
            };
            let desc = a.description.trim();
            if desc.is_empty() {
                format!("- {} → `{name}`", a.asset_id)
            } else {
                format!("- {} → `{name}`: {desc}", a.asset_id)
            }
        })
        .collect();
    let mut out = format!(
        "# Muse batch: {project_id}, {n} videos\n\n\
         {}Paste everything below the line into Muse as one message and attach the files listed under \"Attached files\" (they are in this export folder).\n\n---\n\n\
         Please make the {n} videos below, one at a time, in this order. Each numbered section is a separate video: follow its prompt exactly, use only the attached files it names, keep the attached app UI as captured, and send each finished video (MP4) before starting the next. Name each video with its creative id.\n\n\
         ## Attached files\n{}\n",
        if has_characters {
            "First make the characters with muse_characters.md in the same Muse chat. "
        } else {
            ""
        },
        files.join("\n"),
        n = creatives.len()
    );
    for (i, c) in creatives.iter().enumerate() {
        out.push_str(&format!(
            "\n## {}/{} · {} · {} · {}\n{}\n",
            i + 1,
            creatives.len(),
            c["creative_id"].as_str().unwrap_or(""),
            c["title"].as_str().unwrap_or(""),
            c["aspect_ratio"].as_str().unwrap_or(""),
            c["prompt"].as_str().unwrap_or("").trim()
        ));
    }
    out
}

fn fmt_secs(s: f64) -> String {
    if s.fract() == 0.0 {
        format!("{s:.0}")
    } else {
        format!("{s}")
    }
}

fn secs(v: &Value) -> String {
    v.as_f64().map(fmt_secs).unwrap_or_else(|| "?".into())
}

fn brief_markdown(brief: &Value, c: &Value) -> String {
    let s = |v: &Value| v.as_str().unwrap_or("").to_string();
    let list = |v: &Value| -> String {
        v.as_array()
            .map(|a| {
                a.iter()
                    .filter_map(|x| x.as_str())
                    .map(|x| format!("- {x}\n"))
                    .collect::<String>()
            })
            .unwrap_or_default()
    };
    let mut md = format!(
        "# {} — {}\n\n- Creative: `{}`\n- Trạng thái: **{}**\n- Tỷ lệ: {} ({}), {} giây, ngôn ngữ {}\n- Concept: `{}` · Reference: {}\n- Asset: {}\n\n",
        s(&c["title"]),
        s(&c["aspect_ratio"]),
        s(&c["creative_id"]),
        s(&c["status"]),
        s(&c["aspect_ratio"]),
        s(&c["resolution"]),
        secs(&c["duration_sec"]),
        s(&c["language"]),
        s(&c["concept_id"]),
        str_list(c, "reference_ids").join(", "),
        str_list(c, "asset_ids").join(", "),
    );
    md.push_str(&format!(
        "## Mục tiêu\n{}\n\n## Hook\n{}\n\n",
        s(&brief["objective"]),
        s(&brief["hook"])
    ));
    if let Some(sc) = brief["scenario"].as_object() {
        md.push_str(&format!(
            "## Tình huống\n- Bối cảnh: {}\n- Câu chuyện: {}\n\n",
            sc.get("setting").and_then(Value::as_str).unwrap_or(""),
            sc.get("situation").and_then(Value::as_str).unwrap_or("")
        ));
    }
    if let Some(cast) = c["characters"].as_array().filter(|a| !a.is_empty()) {
        md.push_str("## Nhân vật (AI, hư cấu)\n");
        for ch in cast {
            md.push_str(&format!(
                "- **{}** ({}): {} Trang phục: {}\n",
                ch["character_id"].as_str().unwrap_or(""),
                ch["role"].as_str().unwrap_or(""),
                ch["description"].as_str().unwrap_or(""),
                ch["wardrobe"].as_str().unwrap_or("")
            ));
        }
        md.push('\n');
    }
    md.push_str("## Storyboard\n| Thời gian | Nguồn | Vai trò | Hình ảnh | Nhân vật | Chữ trên màn hình | Voice | Asset |\n|---|---|---|---|---|---|---|---|\n");
    for sc in brief["storyboard"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or(&[])
    {
        let cell = |v: &Value| {
            v.as_str()
                .unwrap_or("")
                .replace('|', "\\|")
                .replace('\n', " ")
        };
        md.push_str(&format!(
            "| {}–{}s | {} | {} | {} | {} | {} | {} | {} |\n",
            secs(&sc["start_sec"]),
            secs(&sc["end_sec"]),
            match sc["source"].as_str() {
                Some("ai") => "AI",
                Some("app") => "app",
                Some("graphic") => "đồ hoạ",
                _ => "",
            },
            cell(&sc["role"]),
            cell(&sc["visual"]),
            str_list(sc, "character_ids").join(", "),
            cell(&sc["on_screen_text"]),
            cell(&sc["voiceover"]),
            match (sc["asset_id"].as_str(), sc["fallback_asset_id"].as_str()) {
                (None, Some(fb)) => format!("(chưa có, tạm dùng {})", fb.replace('|', "\\|")),
                _ => cell(&sc["asset_id"]),
            }
        ));
    }
    md.push_str(&format!(
        "\n## Nhạc / voice / CTA\n- Nhạc: {}\n- Voice: {}\n- CTA: {}\n\n",
        s(&brief["music"]),
        s(&brief["voice"]),
        s(&brief["cta"])
    ));
    md.push_str(&format!(
        "## Prompt cho Muse\n```text\n{}\n```\n\n",
        s(&c["prompt"])
    ));
    if let Some(vi) = brief["prompt_vi"].as_str() {
        md.push_str(&format!("## Bản tiếng Việt\n{vi}\n\n"));
    }
    md.push_str(&format!(
        "## Điều cấm\n{}\n\n",
        s(&brief["negative_prompt"])
    ));
    md.push_str(&format!(
        "## Tiêu chí nghiệm thu\n{}\n",
        list(&brief["acceptance_criteria"])
    ));
    let missing = list(&brief["missing_assets"]);
    if !missing.is_empty() {
        md.push_str(&format!("\n## Còn thiếu asset\n{missing}"));
    }
    md
}

/// RFC 4180 quoting, plus a leading `'` on cells a spreadsheet would run as
/// a formula. UTF-8 with BOM so Excel shows Vietnamese correctly.
pub fn csv_cell(s: &str) -> String {
    let guarded = if s.starts_with(['=', '+', '-', '@', '\t', '\r']) {
        format!("'{s}")
    } else {
        s.to_string()
    };
    if guarded.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", guarded.replace('"', "\"\""))
    } else {
        guarded
    }
}

fn prompts_csv(creatives: &[Value]) -> String {
    let mut out = String::from("\u{feff}");
    out.push_str("creative_id,concept_id,title,aspect_ratio,duration_sec,language,status,asset_ids,prompt\r\n");
    for c in creatives {
        let row = [
            c["creative_id"].as_str().unwrap_or("").to_string(),
            c["concept_id"].as_str().unwrap_or("").to_string(),
            c["title"].as_str().unwrap_or("").to_string(),
            c["aspect_ratio"].as_str().unwrap_or("").to_string(),
            c["duration_sec"].to_string(),
            c["language"].as_str().unwrap_or("").to_string(),
            c["status"].as_str().unwrap_or("").to_string(),
            str_list(c, "asset_ids").join(" "),
            c["prompt"].as_str().unwrap_or("").to_string(),
        ];
        out.push_str(
            &row.iter()
                .map(|v| csv_cell(v))
                .collect::<Vec<_>>()
                .join(","),
        );
        out.push_str("\r\n");
    }
    out
}

fn prompts_txt(creatives: &[Value]) -> String {
    creatives
        .iter()
        .map(|c| {
            format!(
                "=== {} | {} | {} ===\n{}\n",
                c["creative_id"].as_str().unwrap_or(""),
                c["aspect_ratio"].as_str().unwrap_or(""),
                c["status"].as_str().unwrap_or(""),
                c["prompt"].as_str().unwrap_or("")
            )
        })
        .collect::<Vec<_>>()
        .join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn csv_quoting_and_formula_guard() {
        assert_eq!(csv_cell("plain"), "plain");
        assert_eq!(csv_cell("a,b"), "\"a,b\"");
        assert_eq!(csv_cell("say \"hi\""), "\"say \"\"hi\"\"\"");
        assert_eq!(csv_cell("line\nbreak"), "\"line\nbreak\"");
        assert_eq!(csv_cell("=HYPERLINK(\"x\")"), "\"'=HYPERLINK(\"\"x\"\")\"");
        assert_eq!(csv_cell("-5"), "'-5");
    }
}
