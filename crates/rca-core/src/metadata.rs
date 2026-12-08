//! Video metadata from `ffprobe -show_format -show_streams -of json`.

use std::path::Path;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::error::{RcaError, Result};
use crate::ffmpeg::{run, FfmpegTools};

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct VideoMetadata {
    pub duration_sec: f64,
    /// Offset of the first timestamp in the container; scene times are made
    /// relative to it so they match `-ss` seeking.
    pub start_time_sec: f64,
    /// Display size, after applying rotation.
    pub width: u32,
    pub height: u32,
    pub coded_width: u32,
    pub coded_height: u32,
    /// Clockwise display rotation in degrees: 0, 90, 180 or 270.
    pub rotation: i32,
    pub aspect_ratio: String,
    pub fps: Option<f64>,
    /// Average and nominal frame rates differ: probably variable frame rate.
    pub maybe_vfr: bool,
    pub video_codec: String,
    pub has_audio: bool,
    pub audio_codecs: Vec<String>,
    pub container: String,
    pub size_bytes: Option<u64>,
    pub bit_rate: Option<u64>,
}

pub fn probe(tools: &FfmpegTools, input: &Path) -> Result<VideoMetadata> {
    let mut cmd = tools.ffprobe_cmd();
    cmd.args([
        "-v",
        "error",
        "-show_format",
        "-show_streams",
        "-of",
        "json",
    ])
    .arg(input);
    let out = run(cmd)?;
    let v: Value = serde_json::from_slice(&out.stdout)?;
    parse_probe(&v)
}

pub fn parse_probe(v: &Value) -> Result<VideoMetadata> {
    let streams: &[Value] = v["streams"].as_array().map(|a| a.as_slice()).unwrap_or(&[]);
    let video = streams
        .iter()
        .find(|s| {
            s["codec_type"] == "video" && s["disposition"]["attached_pic"].as_i64() != Some(1)
        })
        .ok_or(RcaError::NoVideoStream)?;
    let audio_codecs: Vec<String> = streams
        .iter()
        .filter(|s| s["codec_type"] == "audio")
        .map(|s| s["codec_name"].as_str().unwrap_or("unknown").to_string())
        .collect();

    let coded_width = video["width"].as_u64().unwrap_or(0) as u32;
    let coded_height = video["height"].as_u64().unwrap_or(0) as u32;
    if coded_width == 0 || coded_height == 0 {
        return Err(RcaError::Probe("video stream has no dimensions".into()));
    }
    let rotation = normalize_rotation(read_rotation(video));
    let (width, height) = if rotation % 180 == 90 {
        (coded_height, coded_width)
    } else {
        (coded_width, coded_height)
    };

    let format = &v["format"];
    let duration_sec = num(&format["duration"])
        .or_else(|| num(&video["duration"]))
        .filter(|d| d.is_finite() && *d > 0.0)
        .ok_or_else(|| RcaError::Probe("unknown duration".into()))?;
    let start_time_sec = num(&format["start_time"])
        .filter(|t| t.is_finite())
        .unwrap_or(0.0);

    let avg = video["avg_frame_rate"].as_str().and_then(parse_rational);
    let nominal = video["r_frame_rate"].as_str().and_then(parse_rational);
    let maybe_vfr = match (avg, nominal) {
        (Some(a), Some(n)) => (a - n).abs() > 0.01 * n.max(1.0),
        _ => false,
    };

    Ok(VideoMetadata {
        duration_sec,
        start_time_sec,
        width,
        height,
        coded_width,
        coded_height,
        rotation,
        aspect_ratio: aspect_label(width, height),
        fps: avg.or(nominal).map(|f| (f * 1000.0).round() / 1000.0),
        maybe_vfr,
        video_codec: video["codec_name"]
            .as_str()
            .unwrap_or("unknown")
            .to_string(),
        has_audio: !audio_codecs.is_empty(),
        audio_codecs,
        container: format["format_name"]
            .as_str()
            .unwrap_or("unknown")
            .to_string(),
        size_bytes: num(&format["size"]).map(|n| n as u64),
        bit_rate: num(&format["bit_rate"]).map(|n| n as u64),
    })
}

fn num(v: &Value) -> Option<f64> {
    match v {
        Value::Number(n) => n.as_f64(),
        Value::String(s) => s.trim().parse().ok(),
        _ => None,
    }
}

/// Parses `30000/1001` or `25`; `0/0` and other degenerate rates give None.
pub fn parse_rational(s: &str) -> Option<f64> {
    let (n, d) = s.split_once('/').unwrap_or((s, "1"));
    let n: f64 = n.trim().parse().ok()?;
    let d: f64 = d.trim().parse().ok()?;
    (n > 0.0 && d > 0.0).then(|| n / d)
}

fn read_rotation(video: &Value) -> f64 {
    if let Some(list) = video["side_data_list"].as_array() {
        if let Some(r) = list.iter().find_map(|sd| num(&sd["rotation"])) {
            return r;
        }
    }
    num(&video["tags"]["rotate"]).unwrap_or(0.0)
}

/// Snaps any angle to 0/90/180/270 (ffprobe reports phone video as -90).
pub fn normalize_rotation(r: f64) -> i32 {
    let r = (r.round() as i64).rem_euclid(360);
    (((r + 45) / 90 * 90) % 360) as i32
}

/// Names common ratios (within 3%), otherwise reduces `w:h`.
pub fn aspect_label(w: u32, h: u32) -> String {
    const KNOWN: [(&str, f64); 6] = [
        ("9:16", 9.0 / 16.0),
        ("16:9", 16.0 / 9.0),
        ("1:1", 1.0),
        ("4:5", 0.8),
        ("4:3", 4.0 / 3.0),
        ("3:4", 0.75),
    ];
    if w == 0 || h == 0 {
        return "unknown".into();
    }
    let r = w as f64 / h as f64;
    for (label, k) in KNOWN {
        if (r / k - 1.0).abs() < 0.03 {
            return label.into();
        }
    }
    let g = gcd(w, h);
    format!("{}:{}", w / g, h / g)
}

fn gcd(a: u32, b: u32) -> u32 {
    if b == 0 {
        a
    } else {
        gcd(b, a % b)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn rationals() {
        assert!((parse_rational("30000/1001").unwrap() - 29.97).abs() < 0.01);
        assert_eq!(parse_rational("25"), Some(25.0));
        assert_eq!(parse_rational("0/0"), None);
        assert_eq!(parse_rational("abc"), None);
    }

    #[test]
    fn rotations() {
        assert_eq!(normalize_rotation(-90.0), 270);
        assert_eq!(normalize_rotation(90.0), 90);
        assert_eq!(normalize_rotation(180.0), 180);
        assert_eq!(normalize_rotation(-180.0), 180);
        assert_eq!(normalize_rotation(359.0), 0);
        assert_eq!(normalize_rotation(0.0), 0);
    }

    #[test]
    fn aspect_labels() {
        assert_eq!(aspect_label(1080, 1920), "9:16");
        assert_eq!(aspect_label(1920, 1080), "16:9");
        assert_eq!(aspect_label(720, 720), "1:1");
        assert_eq!(aspect_label(1080, 1350), "4:5");
        assert_eq!(aspect_label(2560, 1080), "64:27");
    }

    #[test]
    fn parses_rotated_phone_video() {
        let v = json!({
            "streams": [
                {"codec_type": "video", "codec_name": "h264", "width": 1920, "height": 1080,
                 "avg_frame_rate": "30/1", "r_frame_rate": "30/1",
                 "side_data_list": [{"side_data_type": "Display Matrix", "rotation": -90}]},
                {"codec_type": "audio", "codec_name": "aac"}
            ],
            "format": {"duration": "12.5", "start_time": "0.000000", "format_name": "mov,mp4", "size": "1000"}
        });
        let m = parse_probe(&v).unwrap();
        assert_eq!((m.width, m.height), (1080, 1920));
        assert_eq!(m.rotation, 270);
        assert_eq!(m.aspect_ratio, "9:16");
        assert!(m.has_audio);
        assert!(!m.maybe_vfr);
        assert_eq!(m.duration_sec, 12.5);
    }

    #[test]
    fn skips_cover_art_and_flags_vfr() {
        let v = json!({
            "streams": [
                {"codec_type": "video", "codec_name": "mjpeg", "width": 300, "height": 300,
                 "disposition": {"attached_pic": 1}},
                {"codec_type": "video", "codec_name": "h264", "width": 1280, "height": 720,
                 "avg_frame_rate": "2400/100", "r_frame_rate": "30/1", "duration": "8.0"}
            ],
            "format": {"format_name": "mp4"}
        });
        let m = parse_probe(&v).unwrap();
        assert_eq!(m.video_codec, "h264");
        assert!(m.maybe_vfr);
        assert!(!m.has_audio);
        assert_eq!(m.duration_sec, 8.0);
    }

    #[test]
    fn rejects_audio_only() {
        let v = json!({"streams": [{"codec_type": "audio"}], "format": {"duration": "3"}});
        assert!(matches!(parse_probe(&v), Err(RcaError::NoVideoStream)));
    }
}
