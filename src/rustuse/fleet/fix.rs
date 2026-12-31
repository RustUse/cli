//! Retain reasons that a facade cannot be planned. Never request a write.
use crate::rustuse::facade::diagnostics::FacadeDiagnostics;
use crate::rustuse::facade::fix::{self, FacadeFixTarget, RepairResult};
use std::collections::BTreeSet;

pub(super) struct Preview {
    pub result: Option<RepairResult>,
    pub blocked: Option<String>,
    pub planned: BTreeSet<usize>,
    pub operational: bool,
}

impl Preview {
    pub fn evaluate(snapshot: &FacadeDiagnostics, targets: &[FacadeFixTarget]) -> Self {
        match fix::preview(snapshot, targets) {
            Ok((result, planned)) => Self {
                result: Some(result),
                planned,
                blocked: None,
                operational: false,
            },
            Err(error) => Self {
                result: None,
                planned: BTreeSet::new(),
                blocked: Some(format!("{error:#}")),
                operational: error.downcast_ref::<std::io::Error>().is_some(),
            },
        }
    }
}
