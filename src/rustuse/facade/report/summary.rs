use crate::rustuse::diagnostics::FilteredDiagnostics;
use crate::rustuse::facade::diagnostics::FacadeDiagnostics;
use crate::rustuse::report::markdown::yes_no;

pub(crate) fn write_summary(
    markdown: &mut String,
    diagnostics: &FacadeDiagnostics,
    selected: &FilteredDiagnostics<'_>,
    filter_active: bool,
) {
    markdown.push_str("# RustUse Facade Report\n\n");
    markdown.push_str("## Summary\n\n");

    markdown.push_str(&format!(
        "- Root: `{}`\n",
        diagnostics.facade.root.display()
    ));
    markdown.push_str(&format!("- Facade: `{}`\n", diagnostics.facade.name));
    markdown.push_str(&format!(
        "- Git: `{}`\n",
        yes_no(diagnostics.facade.has_git())
    ));
    markdown.push_str(&format!(
        "- Cargo.toml: `{}`\n",
        yes_no(diagnostics.facade.has_manifest())
    ));
    markdown.push_str(&format!(
        "- crates/: `{}`\n",
        yes_no(diagnostics.facade.has_crates_dir())
    ));
    markdown.push_str(&format!(
        "- Child crate manifests: `{}`\n",
        diagnostics.facade.crate_count()
    ));
    markdown.push_str(&format!(
        "- Child crates detected: `{}`\n",
        diagnostics.manifest.child_crate_count()
    ));
    markdown.push_str(&format!(
        "- Manifests inspected: `{}`\n",
        diagnostics.manifest.manifest_count()
    ));
    markdown.push_str(&format!(
        "- Issues: `{}`\n",
        selected.selected_issue_count()
    ));
    markdown.push_str(&format!("- Errors: `{}`\n", selected.error_count()));
    markdown.push_str(&format!("- Warnings: `{}`\n", selected.warning_count()));
    markdown.push_str(&format!(
        "- Cargo manifest issues: `{}`\n",
        selected.manifest_issue_count()
    ));
    if filter_active {
        markdown.push_str(&format!(
            "- Total issues: `{}`\n",
            selected.total_issue_count
        ));
        markdown.push_str(&format!(
            "- Total Cargo manifest issues: `{}`\n",
            diagnostics.manifest.issue_count()
        ));
    }
    markdown.push_str(&format!(
        "- Fixable issues: `{}`\n",
        selected.fixable_count()
    ));
    markdown.push_str(&format!(
        "- Manual review required: `{}`\n",
        selected.manual_review_count()
    ));
    markdown.push_str(&format!("- Status: **{}**\n", selected.status()));
    markdown.push_str(&format!(
        "- Overall facade status: **{}**\n\n",
        diagnostics.status()
    ));
}

pub(crate) fn write_notes(markdown: &mut String) {
    markdown.push_str("## Notes\n\n");
    markdown.push_str("- This report is generated from the local filesystem.\n");
    markdown.push_str(
        "- A facade repository is expected to contain `.git`, `Cargo.toml`, and `crates/`.\n",
    );
    markdown.push_str(
        "- Child counts exclude facade name collisions. Every discovered manifest is still inspected.\n",
    );
    markdown.push_str(
        "- Status summarizes selected findings. Overall status and repository inventory cover the entire facade.\n",
    );
    markdown.push('\n');
}
