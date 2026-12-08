//! Scene-cut detection with FFmpeg's `scene` score.

use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::error::Result;
use crate::ffmpeg::{run, FfmpegTools};
use crate::round_ms;

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Scene {
    pub id: String,
    pub start_sec: f64,
    pub end_sec: f64,
}

/// Returns raw cut timestamps (container timeline, not yet offset-corrected).
/// Frames are downscaled first: the score barely changes and it is much faster.
pub fn detect_cuts(tools: &FfmpegTools, input: &Path, threshold: f64) -> Result<Vec<f64>> {
    let filter = format!("scale=320:-2,select='gt(scene,{threshold:.3})',showinfo");
    let mut cmd = tools.ffmpeg_cmd();
    cmd.args(["-nostats", "-i"]).arg(input).args([
        "-map", "0:v:0", "-an", "-sn", "-dn", "-vf", &filter, "-f", "null", "-",
    ]);
    let out = run(cmd)?;
    Ok(parse_showinfo_times(&String::from_utf8_lossy(&out.stderr)))
}

pub fn parse_showinfo_times(stderr: &str) -> Vec<f64> {
    let mut times: Vec<f64> = stderr
        .lines()
        .filter(|l| l.contains("Parsed_showinfo"))
        .filter_map(|l| {
            let rest = &l[l.find("pts_time:")? + "pts_time:".len()..];
            let n: String = rest
                .trim_start()
                .chars()
                .take_while(|c| c.is_ascii_digit() || *c == '.' || *c == '-')
                .collect();
            n.parse::<f64>().ok()
        })
        .filter(|t| t.is_finite())
        .collect();
    times.sort_by(f64::total_cmp);
    times.dedup_by(|a, b| (*a - *b).abs() < 1e-6);
    times
}

/// Splits `[0, duration]` at the cuts, ignoring cuts that would leave a scene
/// shorter than `min_scene_sec`. A video without cuts is a single scene.
pub fn build_scenes(cuts: &[f64], duration: f64, min_scene_sec: f64) -> Vec<Scene> {
    let mut bounds = vec![0.0];
    for &c in cuts {
        let last = *bounds.last().unwrap();
        if c >= last + min_scene_sec && c <= duration - min_scene_sec {
            bounds.push(c);
        }
    }
    bounds.push(duration);
    bounds
        .windows(2)
        .enumerate()
        .map(|(i, w)| Scene {
            id: format!("s{:02}", i + 1),
            start_sec: round_ms(w[0]),
            end_sec: round_ms(w[1]),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_showinfo() {
        let log = "\
[Parsed_showinfo_2 @ 000001] config in time_base: 1/12800, frame_rate: 25/1
[Parsed_showinfo_2 @ 000001] n:   0 pts:  25600 pts_time:2       duration:    512 fmt:yuv420p
[Parsed_showinfo_2 @ 000001] n:   1 pts:  51200 pts_time:4.04    duration:    512 fmt:yuv420p
[Parsed_showinfo_2 @ 000001] n:   1 pts:  51200 pts_time:4.04    duration:    512 fmt:yuv420p
frame=  150 fps=0.0 q=-0.0 Lsize=N/A time=00:00:06.00";
        assert_eq!(parse_showinfo_times(log), vec![2.0, 4.04]);
    }

    #[test]
    fn scenes_from_cuts() {
        let s = build_scenes(&[2.0, 2.1, 4.0, 5.95], 6.0, 0.25);
        assert_eq!(s.len(), 3);
        assert_eq!((s[0].start_sec, s[0].end_sec), (0.0, 2.0));
        assert_eq!((s[1].start_sec, s[1].end_sec), (2.0, 4.0));
        assert_eq!((s[2].id.as_str(), s[2].end_sec), ("s03", 6.0));
    }

    #[test]
    fn single_scene_without_cuts() {
        let s = build_scenes(&[], 10.0, 0.25);
        assert_eq!(s.len(), 1);
        assert_eq!((s[0].start_sec, s[0].end_sec), (0.0, 10.0));
    }
}
