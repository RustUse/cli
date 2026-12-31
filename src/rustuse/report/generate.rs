use std::path::Path;

use anyhow::{Context, Result};

use crate::output::Output;
use crate::rustuse::diagnostics::IssueFilter;
use crate::rustuse::facade::diagnostics::FacadeDiagnostics;
use crate::rustuse::fleet::diagnostics::FleetDiagnostics;
use crate::rustuse::report::subject::ReportSubject;

pub(crate) fn generate_report(
    path: &Path,
    subject: ReportSubject,
    destination: Option<&Path>,
    filter: &IssueFilter,
    output: Output,
) -> Result<bool> {
    let mut complete = true;
    let subject_name = subject.as_str();

    match subject {
        ReportSubject::Facade => {
            let diagnostics = FacadeDiagnostics::inspect(path)?;

            crate::rustuse::facade::report::generate_markdown_report(
                &diagnostics,
                destination,
                filter,
                output,
            )
        },
        ReportSubject::Fleet => {
            let diagnostics = FleetDiagnostics::inspect(path)?;
            complete = diagnostics.failures.is_empty();

            crate::rustuse::fleet::report::generate_markdown_report(
                &diagnostics,
                destination,
                filter,
                output,
            )
        },
    }
    .with_context(|| format!("failed to generate {subject_name} report"))?;
    Ok(complete)
}
