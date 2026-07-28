use std::path::PathBuf;

use anyhow::Result;
use clap::Args;

use crate::commands::DiagnosticFilterArgs;
use crate::output::Output;
use crate::rustuse::diagnostics::FilteredDiagnostics;
use crate::rustuse::facade::diagnostics::FacadeDiagnostics;

#[derive(Debug, Args)]
pub struct DevInspectArgs {
    /// Facade repository path to inspect.
    #[arg(default_value = ".", value_name = "PATH")]
    pub path: PathBuf,

    #[command(flatten)]
    pub(crate) filter: DiagnosticFilterArgs,
}

pub(crate) fn run(args: DevInspectArgs, output: Output) -> Result<()> {
    let diagnostics = FacadeDiagnostics::inspect(&args.path)?;
    let filter = args.filter.issue_filter();
    let selected = FilteredDiagnostics::from_facade(&diagnostics, &filter);
    let selection = if filter.is_active() {
        format!(
            "; selected: {}/{}",
            selected.selected_issue_count(),
            selected.total_issue_count
        )
    } else {
        String::new()
    };
    let summary = format!(
        "RustUse facade inspect - root: {}; errors: {}; warnings: {}{}",
        diagnostics.facade.root.display(),
        selected.error_count(),
        selected.warning_count(),
        selection
    );

    output.record("dev inspect", selected.status(), &summary)
}
