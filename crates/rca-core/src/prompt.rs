//! Fills the ChatGPT prompt templates (Templates A and B in the plan, plus the
//! JSON-fix prompt).

use crate::format_timestamp;
use crate::metadata::VideoMetadata;
use crate::preprocess::FrameRecord;
use crate::scene::Scene;
use crate::Mode;

pub const TEMPLATE_REFERENCE_ANALYSIS: &str =
    include_str!("../../../templates/reference_analysis.md");
pub const TEMPLATE_CREATIVE_DNA: &str = include_str!("../../../templates/creative_dna.md");
pub const TEMPLATE_FIX_JSON: &str = include_str!("../../../templates/fix_json.md");
pub const SCHEMA_REFERENCE_ANALYSIS: &str =
    include_str!("../../../schemas/reference_analysis.schema.json");
pub const SCHEMA_CREATIVE_DNA: &str = include_str!("../../../schemas/creative_dna.schema.json");
pub const TEMPLATE_MUSE_BRIEFS: &str = include_str!("../../../templates/muse_briefs.md");
pub const SCHEMA_BRIEFS: &str = include_str!("../../../schemas/briefs.schema.json");
/// Original photo prompt for Muse, filled from each character's "form".
pub const TEMPLATE_CHARACTER_PHOTO: &str = include_str!("../../../templates/character_photo.json");
/// Identity reference chart prompt for Muse, one per fictional character.
pub const TEMPLATE_CHARACTER_SHEET: &str = include_str!("../../../templates/character_sheet.json");
pub const SCHEMA_APP_PROFILE: &str = include_str!("../../../schemas/app_profile.schema.json");
pub const SCHEMA_TIKTOK_PROFILE: &str = include_str!("../../../schemas/tiktok_profile.schema.json");

/// Replaces every `{{key}}` with its value in one pass, so text inserted from
/// a value (for example JSON returned by ChatGPT) is never re-expanded.
/// Unknown placeholders are kept so a template mistake stays visible.
pub fn render(template: &str, vars: &[(&str, &str)]) -> String {
    let mut out = String::with_capacity(template.len());
    let mut rest = template;
    while let Some(start) = rest.find("{{") {
        out.push_str(&rest[..start]);
        let after = &rest[start + 2..];
        let replaced = after.find("}}").and_then(|end| {
            let key = &after[..end];
            vars.iter()
                .find(|(k, _)| *k == key)
                .map(|(_, v)| (*v, end + 2))
        });
        match replaced {
            Some((value, consumed)) => {
                out.push_str(value);
                rest = &after[consumed..];
            }
            None => {
                out.push_str("{{");
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

pub struct AnalysisPromptInput<'a> {
    pub video_id: &'a str,
    pub mode: Mode,
    pub metadata: &'a VideoMetadata,
    pub scene_threshold: f64,
    pub scenes: &'a [Scene],
    pub frames: &'a [FrameRecord],
    pub contact_sheets: &'a [String],
    /// Where the video came from (URL, views, caption), from a `refs.json`
    /// written by scripts/fetch-refs.mjs next to the video.
    pub source_info: Option<&'a serde_json::Value>,
}

fn source_section(info: Option<&serde_json::Value>) -> String {
    let Some(info) = info else {
        return String::new();
    };
    format!(
        "\n## Nguồn video\n```json\n{}\n```\nLượt xem/thích là số organic lúc tải, không phải số liệu quảng cáo. Có thể nhắc trong \"summary\" để so sánh, nhưng không kết luận hiệu quả từ đó.\n",
        serde_json::to_string_pretty(info).unwrap_or_default()
    )
}

pub fn build_analysis_prompt(input: &AnalysisPromptInput) -> String {
    let m = input.metadata;
    let metadata_json = serde_json::to_string_pretty(&serde_json::json!({
        "duration_sec": m.duration_sec,
        "width": m.width,
        "height": m.height,
        "aspect_ratio": m.aspect_ratio,
        "fps": m.fps,
        "maybe_vfr": m.maybe_vfr,
        "has_audio": m.has_audio,
    }))
    .unwrap_or_default();

    let scene_list = input
        .scenes
        .iter()
        .map(|s| {
            format!(
                "- {}: {} → {} ({:.2}s)",
                s.id,
                format_timestamp(s.start_sec),
                format_timestamp(s.end_sec),
                s.end_sec - s.start_sec
            )
        })
        .collect::<Vec<_>>()
        .join("\n");

    let frame_manifest = input
        .frames
        .iter()
        .map(|f| {
            let roles = f
                .roles
                .iter()
                .map(|r| {
                    serde_json::to_value(r)
                        .ok()
                        .and_then(|v| v.as_str().map(String::from))
                        .unwrap_or_default()
                })
                .collect::<Vec<_>>()
                .join(", ");
            format!(
                "- #{:02} = {} @ {} ({}s) | {} | {}",
                f.index,
                f.frame_id,
                format_timestamp(f.time_sec),
                f.time_sec,
                f.scene_id,
                roles
            )
        })
        .collect::<Vec<_>>()
        .join("\n");

    let sheets = if input.contact_sheets.is_empty() {
        "(không có)".to_string()
    } else {
        input.contact_sheets.join(", ")
    };

    render(
        TEMPLATE_REFERENCE_ANALYSIS,
        &[
            ("video_id", input.video_id),
            ("mode", input.mode.as_str()),
            ("contact_sheets", &sheets),
            ("metadata_json", &metadata_json),
            ("source_info", &source_section(input.source_info)),
            ("scene_threshold", &format!("{:.2}", input.scene_threshold)),
            ("scene_list", &scene_list),
            ("frame_manifest", &frame_manifest),
            ("duration_sec", &format!("{:.2}", m.duration_sec)),
            ("schema", SCHEMA_REFERENCE_ANALYSIS.trim()),
        ],
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn render_replaces_known_keys_only() {
        assert_eq!(render("a {{x}} b {{y}}", &[("x", "1")]), "a 1 b {{y}}");
        assert_eq!(render("{{x}}{{", &[("x", "1")]), "1{{");
    }

    #[test]
    fn render_does_not_reexpand_values() {
        let out = render("{{a}} {{b}}", &[("a", "{{b}}"), ("b", "B")]);
        assert_eq!(out, "{{b}} B");
    }

    #[test]
    fn schema_is_valid_json() {
        let v: serde_json::Value = serde_json::from_str(SCHEMA_REFERENCE_ANALYSIS).unwrap();
        assert_eq!(v["title"], "reference_analysis");
    }

    #[test]
    fn template_has_no_leftover_placeholders_after_render() {
        let keys = [
            "video_id",
            "mode",
            "contact_sheets",
            "metadata_json",
            "source_info",
            "scene_threshold",
            "scene_list",
            "frame_manifest",
            "duration_sec",
            "schema",
        ];
        let vars: Vec<(&str, &str)> = keys.iter().map(|k| (*k, "X")).collect();
        assert!(!render(TEMPLATE_REFERENCE_ANALYSIS, &vars).contains("{{"));
    }
}
