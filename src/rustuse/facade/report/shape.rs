use crate::rustuse::facade::codes::FacadeIssueCode;
use crate::rustuse::facade::diagnostics::FacadeDiagnostics;
use crate::rustuse::facade::issue::FacadeIssueSeverity;
use crate::rustuse::facade::model::FacadeStatus;
use crate::rustuse::report::markdown::yes_no;

pub(crate) fn write_detected_facade_shape(markdown: &mut String, diagnostics: &FacadeDiagnostics) {
    let facade = &diagnostics.facade;

    markdown.push_str("## Facade Shape\n\n");
    markdown.push_str(&format!(
        "- Structure status: **{}**\n",
        detected_shape_status(diagnostics)
    ));
    markdown.push_str(&format!(
        "- Root manifest: `{}`\n",
        facade.root_manifest_display_path()
    ));
    markdown.push_str(&format!(
        "- Child crates directory: `{}`\n\n",
        facade.crates_dir_display_path()
    ));

    markdown.push_str("| Check | Status |\n");
    markdown.push_str("|---|---:|\n");
    markdown.push_str(&format!("| `.git` | {} |\n", yes_no(facade.has_git())));
    markdown.push_str(&format!(
        "| `Cargo.toml` | {} |\n",
        yes_no(facade.has_manifest())
    ));
    markdown.push_str(&format!(
        "| Root facade package | {} |\n",
        yes_no(root_package_present(diagnostics))
    ));
    markdown.push_str(&format!(
        "| `crates/` | {} |\n",
        yes_no(facade.has_crates_dir())
    ));
    markdown.push_str(&format!(
        "| Child crate manifests | {} |\n",
        facade.crate_count()
    ));
    markdown.push('\n');
}

fn detected_shape_status(diagnostics: &FacadeDiagnostics) -> &'static str {
    let mut errors = 0;
    let mut warnings = 0;

    for issue in &diagnostics.issues {
        if !is_shape_issue(issue.code) {
            continue;
        }

        match issue.severity {
            FacadeIssueSeverity::Error => errors += 1,
            FacadeIssueSeverity::Warning => warnings += 1,
        }
    }

    diagnostics
        .facade
        .facade_status()
        .combine(FacadeStatus::from_error_warning_counts(errors, warnings))
        .as_str()
}

fn root_package_present(diagnostics: &FacadeDiagnostics) -> bool {
    diagnostics
        .manifest
        .manifests
        .iter()
        .find(|manifest| manifest.path == std::path::Path::new("Cargo.toml"))
        .is_some_and(|manifest| {
            !manifest
                .issues
                .iter()
                .any(|issue| issue.code == FacadeIssueCode::MissingPackage)
        })
}

const fn is_shape_issue(code: FacadeIssueCode) -> bool {
    matches!(
        code,
        FacadeIssueCode::MissingGitRepository
            | FacadeIssueCode::MissingRootManifest
            | FacadeIssueCode::MissingPackage
            | FacadeIssueCode::MissingCratesDirectory
            | FacadeIssueCode::MissingChildCrates
            | FacadeIssueCode::FacadeChildNameCollision
    )
}
