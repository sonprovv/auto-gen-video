//! Real assets supplied by the user (logo, screenshots, screen recordings).
//! Briefs may only point at IDs listed here.

use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::error::{IoContext, Result};
use crate::hash::sha256_file;
use crate::preprocess::{read_json, write_json};

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum AssetKind {
    Logo,
    Screenshot,
    ScreenRecording,
    Image,
    Video,
    Audio,
    Other,
}

impl AssetKind {
    /// Shows the real app, so it can carry a demo scene.
    pub fn is_app_footage(self) -> bool {
        matches!(self, AssetKind::Screenshot | AssetKind::ScreenRecording)
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Asset {
    pub asset_id: String,
    pub kind: AssetKind,
    /// Absolute path of the original file; nothing is copied until export.
    pub file: String,
    pub sha256: String,
    pub size_bytes: u64,
    /// Free text for ChatGPT, e.g. "screen recording of the colour picker".
    pub description: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct AssetManifest {
    pub assets: Vec<Asset>,
}

impl AssetManifest {
    pub fn get(&self, id: &str) -> Option<&Asset> {
        self.assets.iter().find(|a| a.asset_id == id)
    }
}

const IMAGE_EXT: &[&str] = &["png", "jpg", "jpeg", "webp"];
const VIDEO_EXT: &[&str] = &["mp4", "mov", "webm", "mkv", "m4v"];
const AUDIO_EXT: &[&str] = &["mp3", "wav", "m4a", "aac", "ogg"];

pub fn manifest_path(project: &Path) -> PathBuf {
    project.join("assets").join("manifest.json")
}

/// Missing manifest means no assets yet.
pub fn load_manifest(project: &Path) -> Result<AssetManifest> {
    let path = manifest_path(project);
    if path.is_file() {
        read_json(&path)
    } else {
        Ok(AssetManifest::default())
    }
}

/// Adds every image, video and audio file under `dir` to the manifest. Files
/// already listed (same SHA-256) keep their ID, kind and description, so the
/// manifest can be edited by hand and rescanned safely.
pub fn scan_assets(project: &Path, dir: &Path) -> Result<AssetManifest> {
    let mut manifest = load_manifest(project)?;
    let mut files = Vec::new();
    collect(dir, &mut files)?;
    for file in files {
        let Some(kind) = guess_kind(&file) else {
            continue;
        };
        let sha256 = sha256_file(&file)?;
        let abs = fs::canonicalize(&file).unwrap_or(file.clone());
        let file_str = strip_verbatim(&abs);
        if let Some(existing) = manifest.assets.iter_mut().find(|a| a.sha256 == sha256) {
            existing.file = file_str;
            continue;
        }
        let stem = file
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default();
        let asset_id = unique_id(&manifest, &slug(&stem));
        manifest.assets.push(Asset {
            asset_id,
            kind,
            file: file_str,
            sha256,
            size_bytes: fs::metadata(&file).at(&file)?.len(),
            description: String::new(),
        });
    }
    manifest.assets.sort_by(|a, b| a.asset_id.cmp(&b.asset_id));
    let path = manifest_path(project);
    fs::create_dir_all(path.parent().unwrap()).at(&path)?;
    write_json(&path, &manifest)?;
    Ok(manifest)
}

fn collect(dir: &Path, out: &mut Vec<PathBuf>) -> Result<()> {
    let mut entries: Vec<PathBuf> = fs::read_dir(dir)
        .at(dir)?
        .flatten()
        .map(|e| e.path())
        .collect();
    entries.sort();
    for p in entries {
        if p.is_dir() {
            collect(&p, out)?;
        } else {
            out.push(p);
        }
    }
    Ok(())
}

pub fn guess_kind(path: &Path) -> Option<AssetKind> {
    let ext = path.extension()?.to_str()?.to_ascii_lowercase();
    let stem = path.file_stem()?.to_string_lossy().to_lowercase();
    if IMAGE_EXT.contains(&ext.as_str()) {
        Some(if stem.contains("logo") || stem.contains("icon") {
            AssetKind::Logo
        } else {
            AssetKind::Screenshot
        })
    } else if VIDEO_EXT.contains(&ext.as_str()) {
        Some(AssetKind::ScreenRecording)
    } else if AUDIO_EXT.contains(&ext.as_str()) {
        Some(AssetKind::Audio)
    } else {
        None
    }
}

/// ASCII, lowercase, `_`-separated: safe as an ID and a Windows file name.
pub fn slug(s: &str) -> String {
    let mut out = String::new();
    for c in s.chars() {
        let c = fold_vietnamese(c);
        if c.is_ascii_alphanumeric() {
            out.push(c.to_ascii_lowercase());
        } else if !out.ends_with('_') {
            out.push('_');
        }
    }
    let out = out.trim_matches('_').to_string();
    if out.is_empty() {
        "asset".into()
    } else {
        out
    }
}

fn fold_vietnamese(c: char) -> char {
    const GROUPS: &[(&str, char)] = &[
        ("àáạảãâầấậẩẫăằắặẳẵ", 'a'),
        ("èéẹẻẽêềếệểễ", 'e'),
        ("ìíịỉĩ", 'i'),
        ("òóọỏõôồốộổỗơờớợởỡ", 'o'),
        ("ùúụủũưừứựửữ", 'u'),
        ("ỳýỵỷỹ", 'y'),
        ("đ", 'd'),
    ];
    let lower = c.to_lowercase().next().unwrap_or(c);
    GROUPS
        .iter()
        .find(|(set, _)| set.contains(lower))
        .map(|(_, base)| *base)
        .unwrap_or(c)
}

fn unique_id(m: &AssetManifest, base: &str) -> String {
    if m.get(base).is_none() {
        return base.to_string();
    }
    (2..)
        .map(|n| format!("{base}_{n}"))
        .find(|id| m.get(id).is_none())
        .unwrap()
}

fn strip_verbatim(p: &Path) -> String {
    let s = p.display().to_string();
    s.strip_prefix(r"\\?\").map(String::from).unwrap_or(s)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testutil::TempDir;

    #[test]
    fn slugs() {
        assert_eq!(slug("Màn hình Cài đặt (1)"), "man_hinh_cai_dat_1");
        assert_eq!(slug("LOGO-final"), "logo_final");
        assert_eq!(slug("!!!"), "asset");
    }

    #[test]
    fn kinds() {
        assert_eq!(guess_kind(Path::new("app_logo.png")), Some(AssetKind::Logo));
        assert_eq!(
            guess_kind(Path::new("settings.JPG")),
            Some(AssetKind::Screenshot)
        );
        assert_eq!(
            guess_kind(Path::new("demo.mp4")),
            Some(AssetKind::ScreenRecording)
        );
        assert_eq!(guess_kind(Path::new("notes.txt")), None);
    }

    #[test]
    fn scan_keeps_edits_and_ids() {
        let project = TempDir::new();
        let src = TempDir::new();
        fs::write(src.path().join("Logo.png"), b"logo").unwrap();
        fs::write(src.path().join("demo quay màn hình.mp4"), b"video").unwrap();
        fs::write(src.path().join("readme.txt"), b"skip").unwrap();
        let m = scan_assets(project.path(), src.path()).unwrap();
        assert_eq!(m.assets.len(), 2);
        assert!(m.get("logo").is_some_and(|a| a.kind == AssetKind::Logo));
        assert!(m.get("demo_quay_man_hinh").is_some());

        // Hand edit, then rescan with one new file sharing a name.
        let mut edited = m.clone();
        edited
            .assets
            .iter_mut()
            .find(|a| a.asset_id == "logo")
            .unwrap()
            .description = "main logo".into();
        write_json(&manifest_path(project.path()), &edited).unwrap();
        fs::create_dir_all(src.path().join("v2")).unwrap();
        fs::write(src.path().join("v2").join("logo.png"), b"other logo").unwrap();
        let m = scan_assets(project.path(), src.path()).unwrap();
        assert_eq!(m.assets.len(), 3);
        assert_eq!(m.get("logo").unwrap().description, "main logo");
        assert!(m.get("logo_2").is_some());
    }
}
