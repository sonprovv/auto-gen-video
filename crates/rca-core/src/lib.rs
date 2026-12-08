//! Rust Creative Analyzer core: turns reference videos into analysis packages
//! (metadata, scene list, sampled frames, timestamped contact sheets and a
//! ready-to-paste ChatGPT prompt). No AI runs locally.

pub mod analysis;
pub mod assets;
pub mod briefs;
pub mod check;
pub mod contact_sheet;
pub mod dna;
pub mod error;
pub mod export;
pub mod ffmpeg;
mod font;
pub mod hash;
pub mod metadata;
pub mod preprocess;
pub mod profile;
pub mod project;
pub mod prompt;
pub mod sampler;
pub mod scene;
pub mod schema;

pub use error::{RcaError, Result};

use serde::{Deserialize, Serialize};

/// Bumped whenever preprocessing output changes, so cached packages are rebuilt.
pub const PREPROCESS_VERSION: &str = "2";

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Mode {
    AppAds,
    Tiktok,
}

impl Mode {
    pub fn as_str(self) -> &'static str {
        match self {
            Mode::AppAds => "app_ads",
            Mode::Tiktok => "tiktok",
        }
    }
}

/// Formats seconds as `mm:ss.cc`.
pub fn format_timestamp(t: f64) -> String {
    let cs = (t.max(0.0) * 100.0).round() as u64;
    format!("{:02}:{:02}.{:02}", cs / 6000, (cs / 100) % 60, cs % 100)
}

/// Self-cleaning temporary folder for tests (avoids the `tempfile` crate,
/// whose Windows dependency needs extra build tools on the GNU toolchain).
#[doc(hidden)]
pub mod testutil {
    use std::path::{Path, PathBuf};
    use std::sync::atomic::{AtomicU32, Ordering};

    pub struct TempDir(PathBuf);

    impl TempDir {
        pub fn new() -> Self {
            static COUNTER: AtomicU32 = AtomicU32::new(0);
            let nanos = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.subsec_nanos())
                .unwrap_or(0);
            let name = format!(
                "rca-test-{}-{}-{}",
                std::process::id(),
                COUNTER.fetch_add(1, Ordering::Relaxed),
                nanos
            );
            let dir = std::env::temp_dir().join(name);
            std::fs::create_dir_all(&dir).expect("create temp dir");
            Self(dir)
        }

        pub fn path(&self) -> &Path {
            &self.0
        }
    }

    impl Default for TempDir {
        fn default() -> Self {
            Self::new()
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
}

/// Rounds to milliseconds so JSON output stays readable.
pub(crate) fn round_ms(t: f64) -> f64 {
    (t * 1000.0).round() / 1000.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn timestamp_format() {
        assert_eq!(format_timestamp(0.0), "00:00.00");
        assert_eq!(format_timestamp(5.2), "00:05.20");
        assert_eq!(format_timestamp(65.456), "01:05.46");
        assert_eq!(format_timestamp(-1.0), "00:00.00");
    }
}
