//! End-to-end run on synthetic videos. Skipped (with a message) when FFmpeg
//! is not available.

use std::fs;
use std::path::Path;
use std::process::Command;
use std::sync::atomic::AtomicBool;

use rca_core::ffmpeg::FfmpegTools;
use rca_core::preprocess::{
    read_json, run_batch, FrameRecord, PackageInfo, PreprocessOptions, VideoStatus,
};
use serde_json::Value;

/// 6 s portrait clip: red 2 s, blue 2 s, test pattern 2 s, with a sine tone.
fn make_video(tools: &FfmpegTools, out: &Path) {
    let status = Command::new(&tools.ffmpeg)
        .args(["-hide_banner", "-loglevel", "error"])
        .args(["-f", "lavfi", "-i", "color=c=red:s=360x640:r=25:d=2"])
        .args(["-f", "lavfi", "-i", "color=c=blue:s=360x640:r=25:d=2"])
        .args(["-f", "lavfi", "-i", "testsrc2=s=360x640:r=25:d=2"])
        .args(["-f", "lavfi", "-i", "sine=frequency=440:duration=6"])
        .args(["-filter_complex", "[0:v][1:v][2:v]concat=n=3:v=1:a=0[v]"])
        .args([
            "-map",
            "[v]",
            "-map",
            "3:a",
            "-c:v",
            "libx264",
            "-pix_fmt",
            "yuv420p",
            "-c:a",
            "aac",
            "-shortest",
            "-y",
        ])
        .arg(out)
        .status()
        .expect("run ffmpeg");
    assert!(status.success(), "could not generate test video");
}

#[test]
fn preprocess_batch_end_to_end() {
    let Ok(tools) = FfmpegTools::locate(None) else {
        eprintln!("SKIPPED: ffmpeg not found");
        return;
    };
    let tmp = rca_core::testutil::TempDir::new();
    let inputs_dir = tmp.path().join("mẫu video");
    fs::create_dir_all(&inputs_dir).unwrap();
    let good = inputs_dir.join("video thử nghiệm.mp4");
    make_video(&tools, &good);
    let copy = inputs_dir.join("bản sao.mp4");
    fs::copy(&good, &copy).unwrap();
    let broken = inputs_dir.join("hỏng.mp4");
    fs::write(&broken, b"this is not a video").unwrap();
    let missing = inputs_dir.join("không tồn tại.mp4");

    let out = tmp.path().join("project");
    let mut opts = PreprocessOptions::new(&out);
    opts.extract_audio = true;
    let inputs = vec![good.clone(), copy.clone(), broken.clone(), missing.clone()];
    let cancel = AtomicBool::new(false);

    let report = run_batch(&tools, &inputs, &opts, &cancel, &|_| {}).unwrap();
    assert_eq!(report.total, 4);
    assert_eq!(report.processed, 1, "{report:#?}");
    assert_eq!(report.duplicates, 1);
    assert_eq!(report.failed, 2);
    assert_eq!(report.videos[1].status, VideoStatus::Duplicate);
    assert!(report.videos[2].error.is_some());
    assert!(report.videos[3].error.is_some());

    let ok = &report.videos[0];
    let id = ok.video_id.clone().unwrap();
    assert!(id.starts_with("ref_"));
    assert_eq!(ok.scenes, 3, "{ok:#?}");
    let dir = out.join("references").join(&id);

    // Metadata
    let meta: Value = read_json(&dir.join("metadata.json")).unwrap();
    assert_eq!(meta["metadata"]["width"], 360);
    assert_eq!(meta["metadata"]["height"], 640);
    assert_eq!(meta["metadata"]["aspect_ratio"], "9:16");
    assert_eq!(meta["metadata"]["has_audio"], true);
    let duration = meta["metadata"]["duration_sec"].as_f64().unwrap();
    assert!((duration - 6.0).abs() < 0.2, "duration {duration}");

    // Scenes cut at about 2 s and 4 s.
    let scenes: Value = read_json(&dir.join("scene_list.json")).unwrap();
    let s = scenes["scenes"].as_array().unwrap();
    assert_eq!(s.len(), 3);
    assert!(
        (s[1]["start_sec"].as_f64().unwrap() - 2.0).abs() < 0.15,
        "{scenes}"
    );
    assert!(
        (s[2]["start_sec"].as_f64().unwrap() - 4.0).abs() < 0.15,
        "{scenes}"
    );

    // Frames exist, are ordered, and every scene has one.
    let manifest: Value = read_json(&dir.join("frame_manifest.json")).unwrap();
    let frames: Vec<FrameRecord> = serde_json::from_value(manifest["frames"].clone()).unwrap();
    assert!(frames.len() >= 6, "{} frames", frames.len());
    assert!(frames.windows(2).all(|w| w[0].time_sec < w[1].time_sec));
    for f in &frames {
        assert!(dir.join(&f.file).is_file(), "missing {}", f.file);
    }
    for sid in ["s01", "s02", "s03"] {
        assert!(frames.iter().any(|f| f.scene_id == sid));
    }
    // A frame inside the red scene really is red.
    let red = frames.iter().find(|f| f.scene_id == "s01").unwrap();
    let px = image::open(dir.join(&red.file))
        .unwrap()
        .to_rgb8()
        .get_pixel(180, 320)
        .0;
    assert!(px[0] > 180 && px[2] < 80, "expected red, got {px:?}");

    // Contact sheets, audio, prompt, package.
    let pkg: PackageInfo = read_json(&dir.join("package.json")).unwrap();
    assert!(!pkg.contact_sheets.is_empty());
    for sheet in &pkg.contact_sheets {
        assert!(image::open(dir.join(sheet)).is_ok());
    }
    assert_eq!(pkg.audio.as_deref(), Some("audio.mp3"));
    assert!(dir.join("audio.mp3").metadata().unwrap().len() > 1000);
    let prompt = fs::read_to_string(dir.join("prompt.md")).unwrap();
    assert!(prompt.contains(&id));
    assert!(prompt.contains("#01 = frame_00001"));
    assert!(!prompt.contains("{{"));

    // An imported analysis must survive reprocessing.
    fs::write(dir.join("analysis.json"), "{}").unwrap();

    // Second run hits the cache.
    let again = run_batch(&tools, &inputs[..1], &opts, &cancel, &|_| {}).unwrap();
    assert_eq!(again.cached, 1);

    // Changing a setting rebuilds the package and keeps analysis.json.
    opts.sheet.cols = 2;
    let rebuilt = run_batch(&tools, &inputs[..1], &opts, &cancel, &|_| {}).unwrap();
    assert_eq!(rebuilt.processed, 1);
    assert!(dir.join("analysis.json").is_file());
    assert!(out.join("preprocess_report.json").is_file());
}
