//! Step 3 flow: assets, Template C prompt, brief checks and the Muse export.

use std::fs;
use std::path::Path;

use rca_core::assets::scan_assets;
use rca_core::briefs::{build_briefs_prompt, BriefsOptions};
use rca_core::check::CheckStatus;
use rca_core::export::export;
use rca_core::project::check_project;
use rca_core::testutil::TempDir;
use serde_json::{json, Value};

fn write(path: &Path, v: &Value) {
    fs::write(path, serde_json::to_string_pretty(v).unwrap()).unwrap();
}

fn setup_dna(project: &Path) {
    write(
        &project.join("dna_request.json"),
        &json!({"mode": "app_ads", "reference_ids": ["ref_a", "ref_b"], "concept_count": 2, "profile": null}),
    );
    write(
        &project.join("creative_dna.json"),
        &json!({
            "schema_version": "1.0", "mode": "app_ads", "reference_ids": ["ref_a", "ref_b"],
            "patterns": [
                {"id": "p01", "category": "hook", "description": "neon reveal", "reference_ids": ["ref_a"], "evidence_level": "observed"},
                {"id": "p02", "category": "demo", "description": "fast UI scroll", "reference_ids": ["ref_b"], "evidence_level": "observed"}
            ],
            "style_groups": [], "transferable": [], "not_transferable": [],
            "concepts": [
                {"concept_id": "c1", "title": "Glow", "strategy": "reference_to_creative", "reference_ids": ["ref_a"], "pattern_ids": ["p01"], "hook": "phone lights up", "description": "d", "why_different": "w"},
                {"concept_id": "c2", "title": "Mix", "strategy": "reference_fusion", "reference_ids": ["ref_a", "ref_b"], "pattern_ids": ["p01", "p02"], "hook": "h", "description": "d", "why_different": "w"}
            ],
            "notes": []
        }),
    );
}

fn part(start: f64, end: f64, role: &str, asset: Option<&str>) -> Value {
    json!({
        "start_sec": start, "end_sec": end, "role": role, "visual": format!("{role} shot"),
        "camera": "static", "on_screen_text": if role == "cta" { json!("Download Now") } else { Value::Null },
        "voiceover": null, "asset_id": asset
    })
}

fn brief(
    concept: &str,
    storyboard: Vec<Value>,
    assets: &[&str],
    status: &str,
    missing: &[&str],
) -> Value {
    json!({
        "concept_id": concept, "title": format!("Brief {concept}"), "objective": "installs",
        "hook": "phone lights up", "reference_ids": ["ref_a"], "pattern_ids": ["p01"], "asset_ids": assets,
        "storyboard": storyboard, "music": "upbeat royalty-free", "voice": null, "cta": "Download Now",
        "ratio_notes": [
            {"ratio": "9:16", "notes": "UI centered, text in upper third"},
            {"ratio": "16:9", "notes": "phone left, text right"},
            {"ratio": "1:1", "notes": "crop to phone"}
        ],
        "prompt_en": "Create a 15-second ad. Open with the phone edge glowing, then show the attached real screen recording, end with logo and Download Now.",
        "prompt_vi": "Video 15 giây: mở bằng viền điện thoại phát sáng, rồi quay màn hình thật, kết bằng logo và Download Now.",
        "negative_prompt": "No fake UI, no competitor logos, no prices.",
        "acceptance_criteria": ["Uses the real screen recording", "Text legible on mobile"],
        "status": status, "missing_assets": missing
    })
}

#[test]
fn briefs_and_export_flow() {
    let tmp = TempDir::new();
    let project = tmp.path().join("du_an");
    fs::create_dir_all(&project).unwrap();
    setup_dna(&project);

    let src = TempDir::new();
    fs::write(src.path().join("logo.png"), b"png bytes").unwrap();
    fs::write(src.path().join("demo màn hình.mp4"), b"mp4 bytes").unwrap();
    let manifest = scan_assets(&project, src.path()).unwrap();
    let ids: Vec<&str> = manifest
        .assets
        .iter()
        .map(|a| a.asset_id.as_str())
        .collect();
    assert_eq!(ids, vec!["demo_man_hinh", "logo"]);

    let profile =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/app_profile.example.json");
    let p = build_briefs_prompt(
        &project,
        &BriefsOptions {
            profile: profile.clone(),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(p.request.ratios, vec!["9:16", "16:9", "1:1"]);
    assert_eq!(p.request.duration_sec, 15.0);
    assert_eq!(p.request.language, "en");
    assert_eq!(p.request.concept_ids, vec!["c1", "c2"]);
    let prompt = fs::read_to_string(project.join("briefs_prompt.md")).unwrap();
    assert!(prompt.contains("- logo (logo)"), "{prompt}");
    assert!(prompt.contains("0–3 giây"));
    assert!(prompt.contains("Edge Lighting (example)"));
    assert!(prompt.contains("neon reveal"));
    assert!(!prompt.contains("{{"));

    // Unknown concept and ratio are refused up front.
    let err = build_briefs_prompt(
        &project,
        &BriefsOptions {
            profile: profile.clone(),
            concept_ids: Some(vec!["c9".into()]),
            ..Default::default()
        },
    )
    .unwrap_err();
    assert!(err.to_string().contains("c9"));
    let err = build_briefs_prompt(
        &project,
        &BriefsOptions {
            profile: profile.clone(),
            ratios: Some(vec!["2:1".into()]),
            ..Default::default()
        },
    )
    .unwrap_err();
    assert!(err.to_string().contains("2:1"));
    // Rebuild the real request (the failed calls wrote nothing).
    build_briefs_prompt(
        &project,
        &BriefsOptions {
            profile: profile.clone(),
            ..Default::default()
        },
    )
    .unwrap();

    // A bad answer: short timeline, "ready" without real footage, unknown
    // asset, an unbacked offer, and c2 missing.
    let mut bad = brief(
        "c1",
        vec![
            part(0.0, 3.0, "hook", None),
            part(3.0, 9.0, "demo", Some("logo")),
            part(9.0, 12.0, "cta", Some("ui_fake")),
        ],
        &["logo", "ui_fake"],
        "ready",
        &[],
    );
    bad["prompt_en"] = json!("Create a 15-second vertical ad with a free trial banner and 50% off, then show the logo and Download Now.");
    write(
        &project.join("briefs.json"),
        &json!({"schema_version": "1.0", "mode": "app_ads", "language": "en", "duration_sec": 15, "briefs": [bad]}),
    );
    let result = check_project(&project).unwrap();
    assert_eq!(result.dna.status, CheckStatus::Valid, "{:#?}", result.dna);
    assert_eq!(result.briefs.status, CheckStatus::Invalid);
    let errors: Vec<String> = result.briefs.errors.iter().map(|e| e.to_string()).collect();
    let has = |n: &str| errors.iter().any(|e| e.contains(n));
    assert!(
        has("ends at 12s but the video must last 15s"),
        "{errors:#?}"
    );
    assert!(has("no demo scene uses a real screenshot"), "{errors:#?}");
    assert!(has("unknown asset id \"ui_fake\""), "{errors:#?}");
    assert!(has("no brief for requested concept \"c2\""), "{errors:#?}");
    assert!(result
        .briefs
        .warnings
        .iter()
        .any(|w| w.message.contains("free trial")));
    // One prompt serves three ratios, so naming an orientation is flagged.
    assert!(result
        .briefs
        .warnings
        .iter()
        .any(|w| w.path.ends_with("prompt_en") && w.message.contains("\"vertical\"")));
    assert!(project.join("briefs_fix_prompt.md").is_file());
    assert!(export(&project, false).is_err());

    // A good answer: c1 ready with the screen recording, c2 waiting on assets.
    let timeline = |demo: &str| {
        vec![
            part(0.0, 3.0, "hook", None),
            part(3.0, 9.0, "demo", Some(demo)),
            part(9.0, 12.0, "benefit", None),
            part(12.0, 15.0, "cta", Some("logo")),
        ]
    };
    let c1 = brief(
        "c1",
        timeline("demo_man_hinh"),
        &["demo_man_hinh", "logo"],
        "ready",
        &[],
    );
    let mut c2 = brief(
        "c2",
        timeline("logo"),
        &["logo", "demo_man_hinh"],
        "needs_assets",
        &["screen recording of notification glow"],
    );
    // The hook waits on footage; the screen recording stands in meanwhile.
    c2["storyboard"][0]["fallback_asset_id"] = json!("demo_man_hinh");
    write(
        &project.join("briefs.json"),
        &json!({"schema_version": "1.0", "mode": "app_ads", "language": "en", "duration_sec": 15, "briefs": [c1, c2]}),
    );
    let result = check_project(&project).unwrap();
    assert!(result.briefs.status.is_usable(), "{:#?}", result.briefs);
    assert!(
        result.briefs.warnings.is_empty(),
        "{:#?}",
        result.briefs.warnings
    );
    assert!(!project.join("briefs_fix_prompt.md").exists());

    let s = export(&project, true).unwrap();
    assert_eq!((s.creatives, s.ready, s.needs_assets), (6, 3, 3));
    assert_eq!(s.copied_assets, 2);
    let out = project.join("export");
    let muse: Value =
        serde_json::from_str(&fs::read_to_string(out.join("muse_input.json")).unwrap()).unwrap();
    let creatives = muse["creatives"].as_array().unwrap();
    let ids: Vec<&str> = creatives
        .iter()
        .map(|c| c["creative_id"].as_str().unwrap())
        .collect();
    assert_eq!(
        ids,
        vec!["c1_9x16", "c1_16x9", "c1_1x1", "c2_9x16", "c2_16x9", "c2_1x1"]
    );
    let wide = fs::read_to_string(out.join("creatives/c1_16x9/prompt.txt")).unwrap();
    assert!(
        wide.contains("16:9 horizontal, 1920x1080, 15 seconds"),
        "{wide}"
    );
    assert!(wide.contains("phone left, text right"));
    assert!(
        wide.contains("Attached assets: demo_man_hinh (demo màn hình.mp4), logo (logo.png)"),
        "{wide}"
    );
    let md = fs::read_to_string(out.join("creatives/c2_1x1/brief.md")).unwrap();
    assert!(
        md.contains("needs_assets")
            && md.contains("Còn thiếu asset")
            && md.contains("| 3–9s |  | demo")
            && md.contains("(chưa có, tạm dùng demo_man_hinh)"),
        "{md}"
    );
    let c2_prompt = fs::read_to_string(out.join("creatives/c2_9x16/prompt.txt")).unwrap();
    assert!(
        c2_prompt.contains("use these attached stand-ins for now: 0–3s: demo_man_hinh."),
        "{c2_prompt}"
    );
    let batch = fs::read_to_string(out.join("muse_batch.md")).unwrap();
    assert!(batch.contains("make the 6 videos below"), "{batch}");
    assert!(
        batch.contains("- demo_man_hinh → `assets/demo_man_hinh.mp4`"),
        "{batch}"
    );
    assert!(
        batch.contains("## 6/6 · c2_1x1 · Brief c2 · 1:1"),
        "{batch}"
    );
    let csv = fs::read_to_string(out.join("prompts.csv")).unwrap();
    assert!(csv.starts_with('\u{feff}'));
    assert_eq!(csv.matches("\r\nc").count(), 6, "{csv}");
    assert!(out.join("prompts.txt").is_file() && out.join("report.json").is_file());
    assert!(
        out.join("assets/demo_man_hinh.mp4").is_file() && out.join("assets/logo.png").is_file()
    );
}

/// A scene for story briefs: where it comes from and who is in it.
fn story_part(
    start: f64,
    end: f64,
    role: &str,
    source: &str,
    asset: Option<&str>,
    cast: &[&str],
) -> Value {
    let mut p = part(start, end, role, asset);
    p["source"] = json!(source);
    p["character_ids"] = json!(cast);
    p
}

#[test]
fn story_briefs_with_characters_and_no_voice() {
    let tmp = TempDir::new();
    let project = tmp.path().join("story");
    fs::create_dir_all(&project).unwrap();
    setup_dna(&project);
    let src = TempDir::new();
    fs::write(src.path().join("logo.png"), b"png bytes").unwrap();
    fs::write(src.path().join("demo.mp4"), b"mp4 bytes").unwrap();
    scan_assets(&project, src.path()).unwrap();
    let profile =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/app_profile.example.json");
    let p = build_briefs_prompt(
        &project,
        &BriefsOptions {
            profile,
            concept_ids: Some(vec!["c1".into()]),
            ai_story: true,
            no_voiceover: true,
            ..Default::default()
        },
    )
    .unwrap();
    assert!(p.request.ai_story && p.request.no_voiceover);
    let prompt = fs::read_to_string(project.join("briefs_prompt.md")).unwrap();
    assert!(
        prompt.contains("9. Kịch bản tình huống có cảnh AI"),
        "{prompt}"
    );
    assert!(
        prompt.contains("ít nhất 5 cảnh, mỗi cảnh không quá 4 giây"),
        "{prompt}"
    );
    assert!(prompt.contains("10. Không lời"), "{prompt}");
    assert!(!prompt.contains("{{"));

    // Plain brief: no scenario, no sources, a spoken line, an unknown character.
    let mut bad = brief(
        "c1",
        vec![
            part(0.0, 3.0, "hook", None),
            part(3.0, 9.0, "demo", Some("demo")),
            part(9.0, 15.0, "cta", Some("logo")),
        ],
        &["demo", "logo"],
        "ready",
        &[],
    );
    bad["storyboard"][0]["voiceover"] = json!("Hey, look at this!");
    bad["storyboard"][0]["character_ids"] = json!(["ghost"]);
    write(
        &project.join("briefs.json"),
        &json!({"schema_version": "1.0", "mode": "app_ads", "language": "en", "duration_sec": 15, "briefs": [bad]}),
    );
    let result = check_project(&project).unwrap();
    assert_eq!(result.briefs.status, CheckStatus::Invalid);
    let errors: Vec<String> = result.briefs.errors.iter().map(|e| e.to_string()).collect();
    let has = |n: &str| errors.iter().any(|e| e.contains(n));
    assert!(has("story briefs need a scenario"), "{errors:#?}");
    assert!(has("need \"source\""), "{errors:#?}");
    assert!(has("0 AI scene(s)"), "{errors:#?}");
    assert!(has("no voiceover was requested"), "{errors:#?}");
    assert!(has("unknown character \"ghost\""), "{errors:#?}");

    // A story: Mai is bored with her plain phone, finds the app, smiles.
    let mut good = brief(
        "c1",
        vec![
            story_part(0.0, 3.0, "hook", "ai", None, &["mai"]),
            story_part(3.0, 6.0, "transition", "ai", None, &["mai"]),
            story_part(6.0, 9.0, "demo", "app", Some("demo"), &[]),
            story_part(9.0, 12.0, "benefit", "ai", None, &["mai", "linh"]),
            story_part(12.0, 15.0, "cta", "graphic", Some("logo"), &[]),
        ],
        &["demo", "logo"],
        "ready",
        &[],
    );
    good["scenario"] = json!({"setting": "Dorm room at night, warm desk lamp", "situation": "Mai is bored with her plain phone, finds the app and shows her friend Linh"});
    let characters = json!([
        {"character_id": "mai", "role": "main student", "description": "Vietnamese woman, about 20, slim, round face, long straight black hair with bangs, dark brown eyes, warm light skin, cheerful", "wardrobe": "oversized lavender hoodie", "form": {"age": 20, "face_shape": "soft oval, slightly wider on the left", "eyes": "almond, narrow double lid, dark brown", "eyebrows": "straight, a small gap in the right one", "nose": "low bridge, rounded tip", "lips": "medium, the upper one thinner", "skin": "warm light, pores on the nose", "hair": "long, straight, black", "marks": "one mole under the left eye, from a \"lucky\" day", "makeup": "lip tint only", "body": "slim, 160 cm", "moment": "tidying her desk", "pose": "leaning on the desk", "expression": "half smile", "setting": "dorm room with books and a mug", "lighting": "window on the left"}},
        {"character_id": "linh", "role": "best friend", "description": "Vietnamese woman, about 21, shoulder-length wavy brown hair, oval face, brown eyes, playful and curious", "wardrobe": "white T-shirt and denim jacket", "form": {"age": 21, "face_shape": "soft oval, slightly wider on the left", "eyes": "almond, narrow double lid, dark brown", "eyebrows": "straight, a small gap in the right one", "nose": "low bridge, rounded tip", "lips": "medium, the upper one thinner", "skin": "warm light, pores on the nose", "hair": "long, straight, black", "marks": "a small scar on the chin", "makeup": "lip tint only", "body": "slim, 160 cm", "moment": "tidying her desk", "pose": "leaning on the desk", "expression": "half smile", "setting": "dorm room with books and a mug", "lighting": "window on the left"}}
    ]);
    write(
        &project.join("briefs.json"),
        &json!({"schema_version": "1.0", "mode": "app_ads", "language": "en", "duration_sec": 15, "characters": characters, "briefs": [good]}),
    );
    let result = check_project(&project).unwrap();
    assert!(result.briefs.status.is_usable(), "{:#?}", result.briefs);
    assert!(
        result.briefs.warnings.is_empty(),
        "{:#?}",
        result.briefs.warnings
    );

    export(&project, true).unwrap();
    let out = project.join("export");
    let prompt = fs::read_to_string(out.join("creatives/c1_9x16/prompt.txt")).unwrap();
    assert!(
        prompt
            .contains("Characters (fictional, generated): mai (main student), linh (best friend)."),
        "{prompt}"
    );
    assert!(
        prompt.contains("No voiceover and no spoken lines"),
        "{prompt}"
    );
    let chars = fs::read_to_string(out.join("muse_characters.md")).unwrap();
    assert!(chars.contains("## 1/2 · mai · main student"), "{chars}");
    assert!(
        chars.contains("'Original Character Photo' of mai"),
        "{chars}"
    );
    assert!(
        chars.contains("must not resemble any real or famous person"),
        "{chars}"
    );
    assert!(
        chars.contains("\"outfit\": \"oversized lavender hoodie\""),
        "{chars}"
    );
    assert!(!chars.contains("{{"), "{chars}");
    // Both forms of every character are valid JSON, quotes in values included.
    let forms: Vec<Value> = chars
        .split("```json\n")
        .skip(1)
        .map(|s| serde_json::from_str(s.split("\n```").next().unwrap()).unwrap())
        .collect();
    assert_eq!(forms.len(), 4);
    assert_eq!(
        forms[0]["prompt"]["facial_design_details"]["features"]["eyes"],
        "almond, narrow double lid, dark brown"
    );
    assert!(chars.contains("\"mai character sheet\""), "{chars}");
    assert!(
        chars.contains("Character Identity Fixed Reference Chart"),
        "{chars}"
    );
    let batch = fs::read_to_string(out.join("muse_batch.md")).unwrap();
    assert!(
        batch.contains("First make the characters with muse_characters.md"),
        "{batch}"
    );
    let md = fs::read_to_string(out.join("creatives/c1_9x16/brief.md")).unwrap();
    assert!(
        md.contains("## Tình huống") && md.contains("Dorm room at night"),
        "{md}"
    );
    assert!(md.contains("**mai** (main student)"), "{md}");
    assert!(
        md.contains("| 0–3s | AI | hook | hook shot | mai |"),
        "{md}"
    );
    assert!(
        md.contains("| 9–12s | AI | benefit | benefit shot | mai, linh |"),
        "{md}"
    );
}
