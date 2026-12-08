//! Fills the ChatGPT prompt templates (Template A in the plan).

use crate::format_timestamp;
use crate::metadata::VideoMetadata;
use crate::preprocess::FrameRecord;
use crate::scene::Scene;
use crate::Mode;

pub const TEMPLATE_REFERENCE_ANALYSIS: &str =
    include_str!("../../../templates/reference_analysis.md");
pub const SCHEMA_REFERENCE_ANALYSIS: &str =
    include_str!("../../../schemas/reference_analysis.schema.json");

/// Replaces every `{{key}}` with its value. Unknown placeholders are kept so
/// a template mistake is visible rather than silently blank.
pub fn render(template: &str, vars: &[(&str, &str)]) -> String {
    let mut out = template.to_string();
    for (key, value) in vars {
        out = out.replace(&format!("{{{{{key}}}}}"), value);
    }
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
