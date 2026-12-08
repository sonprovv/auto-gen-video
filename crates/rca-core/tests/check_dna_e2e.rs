//! Step 2 flow without FFmpeg: hand-made packages, pasted ChatGPT answers,
//! checks, fix prompts and the Creative DNA prompt.

use std::fs;
use std::path::Path;

use rca_core::check::CheckStatus;
use rca_core::dna::build_dna_prompt;
use rca_core::project::check_project;
use rca_core::testutil::TempDir;
use serde_json::{json, Value};

/// A 6 s app_ads package with frames 1..=6 at 0.05, 1, 2, 3, 4, 5 s.
fn make_package(project: &Path, id: &str) {
    let dir = project.join("references").join(id);
    fs::create_dir_all(&dir).unwrap();
    let times = [0.05, 1.0, 2.0, 3.0, 4.0, 5.0];
    let frames: Vec<Value> = times
        .iter()
        .enumerate()
        .map(|(i, t)| {
            json!({
                "frame_id": format!("frame_{:05}", i + 1), "index": i + 1, "time_sec": t,
                "timestamp": "", "scene_id": if *t < 3.0 { "s01" } else { "s02" },
                "roles": ["uniform"], "file": format!("frames/frame_{:05}.jpg", i + 1)
            })
        })
        .collect();
    fs::write(
        dir.join("frame_manifest.json"),
        json!({"video_id": id, "frames": frames}).to_string(),
    )
    .unwrap();
    fs::write(
        dir.join("package.json"),
        json!({
            "schema": "rca.package/1", "video_id": id, "mode": "app_ads", "source_path": "x.mp4",
            "sha256": "0", "preprocess_version": "1", "settings_fingerprint": "f", "created_unix": 0,
            "duration_sec": 6.0, "scenes": 2, "frames": 6, "contact_sheets": ["contact_001.jpg"],
            "audio": null, "prompt": "prompt.md", "warnings": []
        })
        .to_string(),
    )
    .unwrap();
}

fn scene(id: &str, start: f64, end: f64, evidence: &[&str], role: &str) -> Value {
    json!({
        "id": id, "start_sec": start, "end_sec": end, "subjects": ["phone"], "action": "shows the app",
        "camera": null, "visual_style": ["dark"], "overlay_text": null, "audio_description": null,
        "role": role, "evidence": evidence, "confidence": "medium"
    })
}

fn valid_analysis(id: &str) -> Value {
    json!({
        "schema_version": "1.0", "video_id": id, "mode": "app_ads", "duration_sec": 6.0,
        "coverage": {"frames": true, "audio": false, "full_video": false},
        "summary": "Phone reveal then app demo",
        "scenes": [
            scene("s01", 0.0, 3.0, &["frame_00001", "#02"], "hook"),
            scene("s02", 3.0, 6.0, &["frame_00004", "frame_00006"], "demo")
        ],
        "creative": {"hook": "reveal", "usp": null, "demo": "UI scroll", "cta": null, "pacing": "fast", "style": "neon"},
        "tiktok": null,
        "app_ads": {"benefit_framing": "speed", "ui_presentation": "full screen", "cta": null, "message": null},
        "creative_patterns": ["visual reveal"],
        "limitations": ["no audio"]
    })
}

#[test]
fn check_and_dna_flow() {
    let tmp = TempDir::new();
    let project = tmp.path();
    make_package(project, "ref_aaaaaaaaaa");
    make_package(project, "ref_bbbbbbbbbb");
    make_package(project, "ref_cccccccccc");
    let a = project.join("references/ref_aaaaaaaaaa");
    let b = project.join("references/ref_bbbbbbbbbb");

    // A: pasted as text with a code fence and chatter.
    fs::write(
        a.join("analysis.txt"),
        format!(
            "Dưới đây là kết quả:\n```json\n{}\n```\nCần gì thêm cứ hỏi.",
            serde_json::to_string_pretty(&valid_analysis("ref_aaaaaaaaaa")).unwrap()
        ),
    )
    .unwrap();

    // B: many mistakes.
    let mut bad = valid_analysis("ref_wrong");
    bad["scenes"] = json!([
        scene("s01", 0.0, 3.5, &["frame_00001"], "hook"),
        scene("s01", 3.0, 7.5, &["frame_00099", "frame_00002"], "demo")
    ]);
    bad.as_object_mut().unwrap().remove("creative");
    bad["mode"] = json!("tiktok_ads");
    fs::write(b.join("analysis.json"), bad.to_string()).unwrap();

    let result = check_project(project).unwrap();
    assert!(result.has_errors());
    let by_id = |id: &str| result.analyses.iter().find(|r| r.subject == id).unwrap();

    let ra = by_id("ref_aaaaaaaaaa");
    assert_eq!(ra.status, CheckStatus::Valid, "{ra:#?}");
    assert!(ra.normalized);
    assert!(a.join("analysis.json").is_file() && a.join("analysis.raw.txt").is_file());

    let rb = by_id("ref_bbbbbbbbbb");
    assert_eq!(rb.status, CheckStatus::Invalid);
    let text: Vec<String> = rb.errors.iter().map(|e| e.to_string()).collect();
    let has = |needle: &str| text.iter().any(|t| t.contains(needle));
    assert!(has("$.video_id"), "{text:#?}");
    assert!(has("missing field \"creative\""), "{text:#?}");
    assert!(has("$.mode"), "{text:#?}");
    assert!(has("duplicate scene id"), "{text:#?}");
    assert!(has("overlaps the previous scene"), "{text:#?}");
    assert!(has("past the end of the video"), "{text:#?}");
    assert!(has("\"frame_00099\" is not a frame"), "{text:#?}");
    // frame_00002 (1 s) is cited for a scene starting at 3 s: warning only.
    assert!(rb
        .warnings
        .iter()
        .any(|w| w.message.contains("outside this scene")));
    let fix = fs::read_to_string(b.join("analysis_fix_prompt.md")).unwrap();
    assert!(fix.contains("frame_00099") && fix.contains("ref_bbbbbbbbbb") && !fix.contains("{{"));

    assert_eq!(by_id("ref_cccccccccc").status, CheckStatus::Missing);
    assert_eq!(result.dna.status, CheckStatus::Missing);

    // DNA prompt uses only the valid analysis.
    let p = build_dna_prompt(project, None, None).unwrap();
    assert_eq!(p.request.reference_ids, vec!["ref_aaaaaaaaaa"]);
    assert_eq!(p.request.concept_count, 3);
    assert_eq!(p.excluded.len(), 2);
    let prompt = fs::read_to_string(project.join("dna_prompt.md")).unwrap();
    assert!(prompt.contains("Phone reveal then app demo"));
    assert!(prompt.contains("(chưa có profile)"));
    assert!(!prompt.contains("{{"));

    // Fix B, add a profile, rebuild.
    fs::write(
        b.join("analysis.json"),
        valid_analysis("ref_bbbbbbbbbb").to_string(),
    )
    .unwrap();
    let profile = project.join("app_profile.json");
    fs::write(
        &profile,
        json!({"name": "Edge Lighting", "verified_features": ["edge glow"]}).to_string(),
    )
    .unwrap();
    let p = build_dna_prompt(project, Some(&profile), Some(2)).unwrap();
    assert_eq!(p.request.reference_ids.len(), 2);
    assert_eq!(p.request.concept_count, 2);
    assert!(
        !b.join("analysis_fix_prompt.md").exists(),
        "stale fix prompt must be removed"
    );
    assert!(fs::read_to_string(project.join("dna_prompt.md"))
        .unwrap()
        .contains("Edge Lighting"));

    // A DNA answer with dangling references.
    let mut dna = json!({
        "schema_version": "1.0", "mode": "app_ads",
        "reference_ids": ["ref_aaaaaaaaaa", "ref_bbbbbbbbbb"],
        "patterns": [
            {"id": "p01", "category": "hook", "description": "neon reveal", "reference_ids": ["ref_aaaaaaaaaa", "ref_bbbbbbbbbb"], "evidence_level": "observed"},
            {"id": "p02", "category": "demo", "description": "UI scroll", "reference_ids": ["ref_bbbbbbbbbb"], "evidence_level": "observed"}
        ],
        "style_groups": [{"id": "g1", "name": "Neon", "description": "dark neon", "reference_ids": ["ref_aaaaaaaaaa"]}],
        "transferable": [{"pattern_id": "p01", "how_to_apply": "open with the phone glowing"}],
        "not_transferable": [{"description": "competitor logo", "reason": "brand", "reference_ids": ["ref_bbbbbbbbbb"]}],
        "concepts": [
            {"concept_id": "c1", "title": "Glow", "strategy": "reference_to_creative", "reference_ids": ["ref_aaaaaaaaaa"], "pattern_ids": ["p01"], "hook": "glow", "description": "d", "why_different": "w"},
            {"concept_id": "c2", "title": "Mix", "strategy": "reference_fusion", "reference_ids": ["ref_aaaaaaaaaa", "ref_bbbbbbbbbb"], "pattern_ids": ["p01", "p02"], "hook": "h", "description": "d", "why_different": "w"}
        ],
        "notes": []
    });
    let good_dna = dna.clone();
    dna["concepts"][0]["pattern_ids"] = json!(["p09"]);
    dna["patterns"][1]["reference_ids"] = json!(["ref_zzz"]);
    fs::write(project.join("creative_dna.json"), dna.to_string()).unwrap();
    let result = check_project(project).unwrap();
    assert!(
        result
            .analyses
            .iter()
            .filter(|r| r.status.is_usable())
            .count()
            == 2
    );
    assert_eq!(result.dna.status, CheckStatus::Invalid);
    let dna_errors: Vec<String> = result.dna.errors.iter().map(|e| e.to_string()).collect();
    assert!(
        dna_errors
            .iter()
            .any(|e| e.contains("unknown pattern id \"p09\"")),
        "{dna_errors:#?}"
    );
    assert!(
        dna_errors
            .iter()
            .any(|e| e.contains("unknown reference id \"ref_zzz\"")),
        "{dna_errors:#?}"
    );
    assert!(project.join("creative_dna_fix_prompt.md").is_file());

    fs::write(project.join("creative_dna.json"), good_dna.to_string()).unwrap();
    let result = check_project(project).unwrap();
    assert_eq!(result.dna.status, CheckStatus::Valid, "{:#?}", result.dna);
    assert!(!project.join("creative_dna_fix_prompt.md").exists());
    assert!(project.join("check_report.json").is_file());
}

#[test]
fn dna_needs_a_valid_analysis() {
    let tmp = TempDir::new();
    make_package(tmp.path(), "ref_aaaaaaaaaa");
    let err = build_dna_prompt(tmp.path(), None, None).unwrap_err();
    assert!(err.to_string().contains("no valid analysis"), "{err}");
}
