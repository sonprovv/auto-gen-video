//! App / TikTok profiles: what is true about the product or channel.

use std::fs;
use std::path::{Path, PathBuf};

use serde_json::Value;

use crate::error::{IoContext, RcaError, Result};
use crate::prompt::{SCHEMA_APP_PROFILE, SCHEMA_TIKTOK_PROFILE};
use crate::schema::validate;
use crate::Mode;

pub const EXAMPLE_APP_PROFILE: &str = include_str!("../../../examples/app_profile.example.json");
pub const EXAMPLE_TIKTOK_PROFILE: &str =
    include_str!("../../../examples/tiktok_profile.example.json");

/// Starting point for a new profile of the given mode.
pub fn example_profile(mode: Mode) -> &'static str {
    match mode {
        Mode::AppAds => EXAMPLE_APP_PROFILE,
        Mode::Tiktok => EXAMPLE_TIKTOK_PROFILE,
    }
}

#[derive(Clone, Debug)]
pub struct Profile {
    pub path: PathBuf,
    pub value: Value,
    /// `target_language` (app) or `language` (TikTok).
    pub language: String,
}

impl Profile {
    /// The app may state its pricing; when it does not, any price or offer
    /// in a brief is unverified.
    pub fn has_pricing(&self) -> bool {
        self.value["pricing"]
            .as_str()
            .is_some_and(|s| !s.trim().is_empty())
    }
}

pub fn load_profile(path: &Path, mode: Mode) -> Result<Profile> {
    let text = fs::read_to_string(path).at(path)?;
    let value: Value = serde_json::from_str(text.trim_start_matches('\u{feff}')).map_err(|e| {
        RcaError::Invalid(format!("profile {} is not valid JSON: {e}", path.display()))
    })?;
    let schema_text = match mode {
        Mode::AppAds => SCHEMA_APP_PROFILE,
        Mode::Tiktok => SCHEMA_TIKTOK_PROFILE,
    };
    let schema: Value = serde_json::from_str(schema_text)?;
    let issues = validate(&schema, &value);
    if !issues.is_empty() {
        let list: Vec<String> = issues.iter().map(|i| format!("  - {i}")).collect();
        return Err(RcaError::Invalid(format!(
            "profile {} does not fit a {} profile:\n{}",
            path.display(),
            mode.as_str(),
            list.join("\n")
        )));
    }
    let key = match mode {
        Mode::AppAds => "target_language",
        Mode::Tiktok => "language",
    };
    let language = value[key].as_str().unwrap_or("en").to_string();
    Ok(Profile {
        path: path.to_path_buf(),
        value,
        language,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testutil::TempDir;

    #[test]
    fn example_profiles_are_valid() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples");
        let app = load_profile(&root.join("app_profile.example.json"), Mode::AppAds).unwrap();
        assert_eq!(app.language, "en");
        assert!(!app.has_pricing());
        let tiktok = load_profile(&root.join("tiktok_profile.example.json"), Mode::Tiktok).unwrap();
        assert_eq!(tiktok.language, "vi");
    }

    #[test]
    fn rejects_profile_without_verified_features() {
        let dir = TempDir::new();
        let p = dir.path().join("p.json");
        fs::write(
            &p,
            r#"{"name":"X","short_description":"d","verified_features":[],"target_language":"en"}"#,
        )
        .unwrap();
        let err = load_profile(&p, Mode::AppAds).unwrap_err().to_string();
        assert!(err.contains("verified_features"), "{err}");
        // A TikTok profile is not an app profile.
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples");
        assert!(load_profile(&root.join("tiktok_profile.example.json"), Mode::AppAds).is_err());
    }
}
