use std::path::PathBuf;

use anyhow::Result;
use clap::Args;

use crate::commands::DiagnosticFilterArgs;
use crate::output::Output;
use crate::rustuse::report::generate::generate_report;
use crate::rustuse::report::subject::ReportSubject;

#[derive(Debug, Args)]
pub struct DevReportArgs {
    /// Path to report.
    #[arg(default_value = ".", value_name = "PATH")]
    pub path: PathBuf,

    /// Write the Markdown report to PATH.
    #[arg(long, value_name = "PATH")]
    pub output: Option<PathBuf>,

    #[arg(from_global)]
    pub fleet: bool,

    #[command(flatten)]
    pub(crate) filter: DiagnosticFilterArgs,
}

pub(crate) fn run(args: DevReportArgs, output: Output) -> Result<bool> {
    let subject = if args.fleet {
        ReportSubject::Fleet
    } else {
        ReportSubject::Facade
    };

    generate_report(
        &args.path,
        subject,
        args.output.as_deref(),
        &args.filter.issue_filter(),
        output,
    )
}
