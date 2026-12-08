//! One call that checks everything the user pasted back into a project.

use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::analysis::{check_analysis, load_packages};
use crate::briefs::check_briefs;
use crate::check::{CheckReport, CheckStatus};
use crate::dna::check_dna;
use crate::error::Result;
use crate::preprocess::write_json;

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct ProjectCheck {
    pub analyses: Vec<CheckReport>,
    pub dna: CheckReport,
    pub briefs: CheckReport,
}

impl ProjectCheck {
    pub fn has_errors(&self) -> bool {
        self.analyses
            .iter()
            .chain([&self.dna, &self.briefs])
            .any(|r| r.status == CheckStatus::Invalid)
    }
}

/// Checks every video's analysis, the Creative DNA and the Muse briefs, and
/// writes the summary to `<project>/check_report.json`.
pub fn check_project(project: &Path) -> Result<ProjectCheck> {
    let mut analyses = Vec::new();
    for pkg in load_packages(project)? {
        analyses.push(check_analysis(&pkg)?);
    }
    let result = ProjectCheck {
        analyses,
        dna: check_dna(project)?,
        briefs: check_briefs(project)?,
    };
    write_json(&project.join("check_report.json"), &result)?;
    Ok(result)
}
