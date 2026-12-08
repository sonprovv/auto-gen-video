//! Chooses which timestamps to extract: start/middle/end of every scene plus
//! uniform samples, so single-shot videos are covered too.

use serde::{Deserialize, Serialize};

use crate::round_ms;
use crate::scene::Scene;

/// Ordered by priority: when the frame budget is exceeded, later roles go first.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[serde(rename_all = "snake_case")]
pub enum FrameRole {
    SceneStart,
    SceneMid,
    Uniform,
    SceneEnd,
}

/// A chosen timestamp and the roles merged into it, most important first.
type Picked = (f64, Vec<FrameRole>);

#[derive(Clone, Debug)]
pub struct SamplingConfig {
    /// Uniform samples per second.
    pub fps: f64,
    pub max_frames: usize,
    /// Candidates closer than this merge into one frame.
    pub min_gap_sec: f64,
}

impl Default for SamplingConfig {
    fn default() -> Self {
        Self {
            fps: 1.0,
            max_frames: 48,
            min_gap_sec: 0.3,
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct PlannedFrame {
    pub time_sec: f64,
    pub roles: Vec<FrameRole>,
    pub scene_id: String,
}

pub fn plan_frames(duration: f64, scenes: &[Scene], cfg: &SamplingConfig) -> Vec<PlannedFrame> {
    // Seeking to the exact end returns nothing, so stay slightly before it.
    let last = (duration - 0.1).max(0.0);
    let clamp = |t: f64| t.clamp(0.0, last);
    let gap = if cfg.fps > 0.0 {
        cfg.min_gap_sec.min(0.5 / cfg.fps)
    } else {
        cfg.min_gap_sec
    };

    let mut candidates: Vec<(f64, FrameRole)> = Vec::new();
    for s in scenes {
        let len = s.end_sec - s.start_sec;
        candidates.push((
            clamp(s.start_sec + 0.05f64.min(len / 4.0)),
            FrameRole::SceneStart,
        ));
        candidates.push((clamp(s.start_sec + len / 2.0), FrameRole::SceneMid));
        if len > 1.0 {
            candidates.push((clamp(s.end_sec - 0.15), FrameRole::SceneEnd));
        }
    }
    if cfg.fps > 0.0 {
        let step = 1.0 / cfg.fps;
        let mut i = 0u32;
        loop {
            let t = i as f64 * step;
            if t >= duration {
                break;
            }
            candidates.push((clamp(t), FrameRole::Uniform));
            i += 1;
        }
    }

    // Highest priority first, so a merged frame keeps its most important role
    // as roles[0]. Candidates only merge inside one scene: the last frame
    // before a cut and the first frame after it show different shots.
    candidates.sort_by(|a, b| a.1.cmp(&b.1).then(a.0.total_cmp(&b.0)));
    let mut picked: Vec<Picked> = Vec::new();
    for (t, role) in candidates {
        let scene = scene_at(scenes, t);
        if let Some(p) = picked
            .iter_mut()
            .find(|p| (p.0 - t).abs() < gap && scene_at(scenes, p.0) == scene)
        {
            if !p.1.contains(&role) {
                p.1.push(role);
            }
            continue;
        }
        picked.push((t, vec![role]));
    }

    if picked.len() > cfg.max_frames {
        picked = cap(picked, cfg.max_frames);
    }
    picked.sort_by(|a, b| a.0.total_cmp(&b.0));

    picked
        .into_iter()
        .map(|(t, roles)| PlannedFrame {
            time_sec: round_ms(t),
            roles,
            scene_id: scene_at(scenes, t),
        })
        .collect()
}

/// Fills the budget role by role; the role that overflows is thinned evenly
/// over time.
fn cap(picked: Vec<Picked>, max: usize) -> Vec<Picked> {
    let mut groups: Vec<(FrameRole, Vec<Picked>)> = Vec::new();
    for item in picked {
        let role = item.1[0];
        match groups.iter_mut().find(|g| g.0 == role) {
            Some(g) => g.1.push(item),
            None => groups.push((role, vec![item])),
        }
    }
    groups.sort_by_key(|g| g.0);

    let mut out = Vec::with_capacity(max);
    for (_, mut items) in groups {
        let room = max - out.len();
        if room == 0 {
            break;
        }
        items.sort_by(|a, b| a.0.total_cmp(&b.0));
        out.extend(evenly(items, room));
    }
    out
}

fn evenly<T>(items: Vec<T>, k: usize) -> Vec<T> {
    let n = items.len();
    if k >= n {
        return items;
    }
    if k == 0 {
        return Vec::new();
    }
    let wanted: Vec<usize> = if k == 1 {
        vec![n / 2]
    } else {
        (0..k).map(|i| i * (n - 1) / (k - 1)).collect()
    };
    items
        .into_iter()
        .enumerate()
        .filter(|(i, _)| wanted.contains(i))
        .map(|(_, x)| x)
        .collect()
}

fn scene_at(scenes: &[Scene], t: f64) -> String {
    scenes
        .iter()
        .find(|s| t >= s.start_sec && t < s.end_sec)
        .or(scenes.last())
        .map(|s| s.id.clone())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scene::build_scenes;

    #[test]
    fn covers_every_scene_and_stays_inside_duration() {
        let scenes = build_scenes(&[2.0, 4.0], 6.0, 0.25);
        let frames = plan_frames(6.0, &scenes, &SamplingConfig::default());
        for s in ["s01", "s02", "s03"] {
            assert!(frames
                .iter()
                .any(|f| f.scene_id == s && f.roles.contains(&FrameRole::SceneStart)));
        }
        assert!(frames.iter().all(|f| f.time_sec >= 0.0 && f.time_sec < 6.0));
        assert!(frames.windows(2).all(|w| w[0].time_sec < w[1].time_sec));
        // Within a scene, merged candidates keep at least the configured spacing.
        assert!(frames
            .windows(2)
            .filter(|w| w[0].scene_id == w[1].scene_id)
            .all(|w| w[1].time_sec - w[0].time_sec >= 0.3 - 1e-9));
    }

    #[test]
    fn never_merges_across_a_cut() {
        let scenes = build_scenes(&[5.0], 10.0, 0.25);
        let frames = plan_frames(10.0, &scenes, &SamplingConfig::default());
        let end_s01 = frames
            .iter()
            .find(|f| f.roles.contains(&FrameRole::SceneEnd) && f.scene_id == "s01");
        assert!(end_s01.is_some(), "{frames:#?}");
        for f in &frames {
            if f.roles.contains(&FrameRole::SceneEnd) {
                let s = scenes.iter().find(|s| s.id == f.scene_id).unwrap();
                assert!(
                    s.end_sec - f.time_sec < 0.5,
                    "end frame {f:?} far from end of {}",
                    s.id
                );
            }
        }
    }

    #[test]
    fn single_shot_video_gets_uniform_frames() {
        let scenes = build_scenes(&[], 10.0, 0.25);
        let frames = plan_frames(10.0, &scenes, &SamplingConfig::default());
        assert!(frames.len() >= 10, "got {}", frames.len());
    }

    #[test]
    fn respects_budget_and_keeps_scene_starts() {
        let cuts: Vec<f64> = (1..40).map(|i| i as f64 * 1.5).collect();
        let scenes = build_scenes(&cuts, 60.0, 0.25);
        let cfg = SamplingConfig {
            max_frames: 45,
            ..Default::default()
        };
        let frames = plan_frames(60.0, &scenes, &cfg);
        assert_eq!(frames.len(), 45);
        let starts = frames
            .iter()
            .filter(|f| f.roles[0] == FrameRole::SceneStart)
            .count();
        assert_eq!(starts, scenes.len());
    }

    #[test]
    fn very_short_video() {
        let scenes = build_scenes(&[], 0.2, 0.25);
        let frames = plan_frames(0.2, &scenes, &SamplingConfig::default());
        assert!(!frames.is_empty());
        assert!(frames.iter().all(|f| f.time_sec <= 0.1 + 1e-9));
    }

    #[test]
    fn evenly_picks_ends() {
        assert_eq!(evenly(vec![0, 1, 2, 3, 4], 3), vec![0, 2, 4]);
        assert_eq!(evenly(vec![0, 1, 2], 5), vec![0, 1, 2]);
        assert_eq!(evenly(vec![0, 1, 2], 1), vec![1]);
    }
}
