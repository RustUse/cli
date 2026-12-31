use crate::rustuse::facade::fix::apply::batch::Progress;
use serde::Serialize;

#[derive(Default, Serialize)]
pub(crate) struct Outcome {
    pub name: String,
    pub status: &'static str,
    pub reason: Option<String>,
    pub unrelated_changes: bool,
    pub planned: usize,
    pub skipped: usize,
    pub resolved: usize,
    pub remaining: Option<usize>,
    #[serde(flatten)]
    pub progress: Progress,
}

#[derive(Default, Serialize)]
pub(crate) struct Execution {
    pub status: &'static str,
    pub reason: Option<String>,
    pub inventory_facades: usize,
    pub selected: usize,
    pub eligible: usize,
    pub blocked: usize,
    pub attempted: usize,
    pub verified: usize,
    pub unchanged: usize,
    pub failed: usize,
    pub unattempted: usize,
    pub rolled_back: usize,
    pub recovery_required: usize,
    pub resolved: usize,
    pub reverted: usize,
    pub repositories: Vec<Outcome>,
}

impl Execution {
    pub fn summarize(&mut self) {
        let count = |status: &str| {
            self.repositories
                .iter()
                .filter(|r| r.status == status)
                .count()
        };
        self.unchanged = count("unchanged");
        self.blocked = count("blocked");
        self.eligible = self.repositories.len() - self.blocked;
        self.verified = count("verified");
        self.rolled_back = count("rolled-back");
        self.recovery_required = count("recovery-required");
        self.failed = count("failed") + self.rolled_back + self.recovery_required;
        self.attempted = self.verified + self.failed;
        self.unattempted = count("unattempted");
        self.resolved = self.repositories.iter().map(|r| r.resolved).sum();
        self.reverted = self.repositories.iter().map(|r| r.progress.reverted).sum();
    }
}
