//! Stage 3 of the plan: bundle the valid analyses into the Creative DNA prompt
//! (Template B) and check the `creative_dna.json` that comes back.

use std::collections::HashSet;
use std::fs;
use std::path::Path;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::analysis::{check_analysis, load_packages};
use crate::check::{check_document, str_list, CheckReport, CheckSpec, CheckStatus, Findings};
use crate::error::{IoContext, RcaError, Result};
use crate::preprocess::{read_json, write_json};
use crate::prompt::{render, SCHEMA_CREATIVE_DNA, TEMPLATE_CREATIVE_DNA};
use crate::Mode;

/// Saved next to the prompt so the returned DNA can be checked against what
/// was asked for.
#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct DnaRequest {
    pub mode: Mode,
    pub reference_ids: Vec<String>,
    pub concept_count: usize,
    pub profile: Option<String>,
}

#[derive(Debug)]
pub struct DnaPrompt {
    pub prompt_file: String,
    pub request: DnaRequest,
    /// Videos left out, with why.
    pub excluded: Vec<(String, CheckStatus)>,
}

pub fn default_concept_count(mode: Mode) -> usize {
    match mode {
        Mode::AppAds => 3,
        Mode::Tiktok => 4,
    }
}

pub fn build_dna_prompt(
    project: &Path,
    profile_path: Option<&Path>,
    concept_count: Option<usize>,
) -> Result<DnaPrompt> {
    let packages = load_packages(project)?;
    let modes: HashSet<&str> = packages.iter().map(|p| p.info.mode.as_str()).collect();
    if modes.len() > 1 {
        return Err(RcaError::Invalid(
            "the project mixes app_ads and tiktok videos; preprocess them into separate projects"
                .into(),
        ));
    }

    let mut analyses = Vec::new();
    let mut ids = Vec::new();
    let mut excluded = Vec::new();
    for pkg in &packages {
        let report = check_analysis(pkg)?;
        if report.status.is_usable() {
            let v: Value = read_json(&pkg.dir.join("analysis.json"))?;
            analyses.push(serde_json::to_string(&v)?);
            ids.push(pkg.info.video_id.clone());
        } else {
            excluded.push((pkg.info.video_id.clone(), report.status));
        }
    }
    let Some(first) = packages.first() else {
        return Err(RcaError::Invalid(
            "no preprocessed videos in this project".into(),
        ));
    };
    if analyses.is_empty() {
        return Err(RcaError::Invalid(
            "no valid analysis.json yet; run `rca check` and fix the reported files".into(),
        ));
    }
    let mode = first.info.mode;

    let profile_text = match profile_path {
        Some(p) => {
            let text = fs::read_to_string(p).at(p)?;
            let v: Value =
                serde_json::from_str(text.trim_start_matches('\u{feff}')).map_err(|e| {
                    RcaError::Invalid(format!("profile {} is not valid JSON: {e}", p.display()))
                })?;
            format!("```json\n{}\n```", serde_json::to_string_pretty(&v)?)
        }
        None => "(chưa có profile)".to_string(),
    };

    let request = DnaRequest {
        mode,
        reference_ids: ids,
        concept_count: concept_count
            .unwrap_or_else(|| default_concept_count(mode))
            .max(1),
        profile: profile_path.map(|p| p.display().to_string()),
    };
    let prompt = render(
        TEMPLATE_CREATIVE_DNA,
        &[
            ("reference_count", &request.reference_ids.len().to_string()),
            ("mode", mode.as_str()),
            ("analyses", &analyses.join("\n")),
            ("profile", &profile_text),
            ("reference_ids", &request.reference_ids.join(", ")),
            ("concept_count", &request.concept_count.to_string()),
            ("schema", SCHEMA_CREATIVE_DNA.trim()),
        ],
    );
    let prompt_file = "dna_prompt.md".to_string();
    let path = project.join(&prompt_file);
    fs::write(&path, prompt).at(&path)?;
    write_json(&project.join("dna_request.json"), &request)?;
    Ok(DnaPrompt {
        prompt_file,
        request,
        excluded,
    })
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct ProjectCheck {
    pub analyses: Vec<CheckReport>,
    pub dna: CheckReport,
}

impl ProjectCheck {
    pub fn has_errors(&self) -> bool {
        self.analyses
            .iter()
            .chain(std::iter::once(&self.dna))
            .any(|r| r.status == CheckStatus::Invalid)
    }
}

/// Checks every video's analysis and the Creative DNA, and writes the
/// summary to `<project>/check_report.json`.
pub fn check_project(project: &Path) -> Result<ProjectCheck> {
    let mut analyses = Vec::new();
    for pkg in load_packages(project)? {
        analyses.push(check_analysis(&pkg)?);
    }
    let result = ProjectCheck {
        analyses,
        dna: check_dna(project)?,
    };
    write_json(&project.join("check_report.json"), &result)?;
    Ok(result)
}

/// Checks `<project>/creative_dna.json`. Reference IDs are checked against the
/// videos that had a valid analysis when the prompt was built.
pub fn check_dna(project: &Path) -> Result<CheckReport> {
    let request: Option<DnaRequest> = read_json(&project.join("dna_request.json")).ok();
    let known: Vec<String> = match &request {
        Some(r) => r.reference_ids.clone(),
        None => load_packages(project)?
            .into_iter()
            .map(|p| p.info.video_id)
            .collect(),
    };
    let spec = CheckSpec {
        dir: project,
        base: "creative_dna",
        subject: "Creative DNA",
        schema: SCHEMA_CREATIVE_DNA,
        fix_context: format!("Reference ID hợp lệ: {}.", known.join(", ")),
    };
    check_document(&spec, |v| dna_semantics(v, &known, request.as_ref()))
}

fn dna_semantics(v: &Value, known: &[String], request: Option<&DnaRequest>) -> Findings {
    let mut f = Findings::default();
    let known: HashSet<&str> = known.iter().map(String::as_str).collect();
    let check_refs = |f: &mut Findings, path: String, refs: Vec<&str>| {
        for r in refs {
            if !known.contains(r) {
                f.error(&path, format!("unknown reference id \"{r}\""));
            }
        }
    };

    check_refs(
        &mut f,
        "$.reference_ids".into(),
        str_list(v, "reference_ids"),
    );
    let listed: HashSet<&str> = str_list(v, "reference_ids").into_iter().collect();
    for k in &known {
        if !listed.contains(k) {
            f.warn(
                "$.reference_ids",
                format!("analyzed video \"{k}\" is not listed"),
            );
        }
    }
    if let Some(r) = request {
        if v["mode"].as_str().is_some_and(|m| m != r.mode.as_str()) {
            f.error("$.mode", format!("must be \"{}\"", r.mode.as_str()));
        }
    }

    let empty = Vec::new();
    let patterns = v["patterns"].as_array().unwrap_or(&empty);
    let mut pattern_ids = HashSet::new();
    for (i, p) in patterns.iter().enumerate() {
        if let Some(id) = p["id"].as_str() {
            if !pattern_ids.insert(id) {
                f.error(
                    format!("$.patterns[{i}].id"),
                    format!("duplicate pattern id \"{id}\""),
                );
            }
        }
        check_refs(
            &mut f,
            format!("$.patterns[{i}].reference_ids"),
            str_list(p, "reference_ids"),
        );
    }
    for (i, g) in v["style_groups"]
        .as_array()
        .unwrap_or(&empty)
        .iter()
        .enumerate()
    {
        check_refs(
            &mut f,
            format!("$.style_groups[{i}].reference_ids"),
            str_list(g, "reference_ids"),
        );
    }
    for (i, t) in v["transferable"]
        .as_array()
        .unwrap_or(&empty)
        .iter()
        .enumerate()
    {
        if let Some(pid) = t["pattern_id"].as_str() {
            if !pattern_ids.contains(pid) {
                f.error(
                    format!("$.transferable[{i}].pattern_id"),
                    format!("unknown pattern id \"{pid}\""),
                );
            }
        }
    }
    for (i, n) in v["not_transferable"]
        .as_array()
        .unwrap_or(&empty)
        .iter()
        .enumerate()
    {
        check_refs(
            &mut f,
            format!("$.not_transferable[{i}].reference_ids"),
            str_list(n, "reference_ids"),
        );
    }

    let concepts = v["concepts"].as_array().unwrap_or(&empty);
    let mut concept_ids = HashSet::new();
    let mut strategies = HashSet::new();
    for (i, c) in concepts.iter().enumerate() {
        let path = format!("$.concepts[{i}]");
        if let Some(id) = c["concept_id"].as_str() {
            if !concept_ids.insert(id) {
                f.error(
                    format!("{path}.concept_id"),
                    format!("duplicate concept id \"{id}\""),
                );
            }
        }
        let refs = str_list(c, "reference_ids");
        let ref_count = refs.len();
        check_refs(&mut f, format!("{path}.reference_ids"), refs);
        for pid in str_list(c, "pattern_ids") {
            if !pattern_ids.contains(pid) {
                f.error(
                    format!("{path}.pattern_ids"),
                    format!("unknown pattern id \"{pid}\""),
                );
            }
        }
        if let Some(s) = c["strategy"].as_str() {
            strategies.insert(s);
            if s == "reference_fusion" && ref_count < 2 {
                f.warn(
                    format!("{path}.reference_ids"),
                    "reference_fusion should combine at least 2 references",
                );
            }
        }
    }
    if let Some(r) = request {
        if !concepts.is_empty() && concepts.len() != r.concept_count {
            f.warn(
                "$.concepts",
                format!(
                    "{} concepts returned, {} requested",
                    concepts.len(),
                    r.concept_count
                ),
            );
        }
    }
    if concepts.len() >= 2 && known.len() >= 2 && strategies.len() < 2 {
        f.warn(
            "$.concepts",
            "only one strategy used; the prompt asks for both",
        );
    }
    f
}
