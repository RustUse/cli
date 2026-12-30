//! Inspects files whose canonical contents are managed by RustUse templates.

use std::fs;
use std::io::ErrorKind;
use std::path::Path;

use anyhow::{Result, bail};

use super::codes::FacadeIssueCode;
use super::issue::{FacadeIssue, FacadeIssueSeverity, FacadeIssueSurface, FacadeRepairDescriptor};
use crate::rustuse::template::{
    TemplateFile, TemplateKind, TemplateScope, facade_templates, normalized_contents,
};

/// Inspects all facade files registered for repair management.
pub(crate) fn inspect_managed_files(root: &Path) -> Result<Vec<FacadeIssue>> {
    let mut issues = Vec::new();

    for template in facade_templates(TemplateScope::Repair) {
        inspect_managed_file(root, template, &mut issues)?;
    }

    Ok(issues)
}

fn inspect_managed_file(
    root: &Path,
    template: &TemplateFile,
    issues: &mut Vec<FacadeIssue>,
) -> Result<()> {
    if template.kind != TemplateKind::Static {
        bail!(
            "repair template `{}` is not a static managed file",
            template.destination
        );
    }

    let relative_path = Path::new(template.destination);
    let absolute_path = root.join(relative_path);
    let expected = normalized_contents(template.source);

    match fs::read_to_string(&absolute_path) {
        Ok(actual) => {
            if normalized_contents(&actual) != expected {
                issues.push(
                    FacadeIssue::warning(
                        FacadeIssueCode::InvalidManagedFile,
                        Some(relative_path.to_path_buf()),
                        format!(
                            "managed file `{}` differs from the canonical template",
                            relative_path.display()
                        ),
                    )
                    .with_surface(FacadeIssueSurface::ManagedFile)
                    .with_repair(FacadeRepairDescriptor::managed_file(
                        relative_path,
                        Some(actual),
                    )),
                );
            }
        },
        Err(error) if error.kind() == ErrorKind::NotFound => {
            issues.push(
                FacadeIssue::warning(
                    FacadeIssueCode::MissingManagedFile,
                    Some(relative_path.to_path_buf()),
                    format!("managed file `{}` is missing", relative_path.display()),
                )
                .with_surface(FacadeIssueSurface::ManagedFile)
                .with_repair(FacadeRepairDescriptor::managed_file(relative_path, None)),
            );
        },
        Err(error) => {
            issues.push(
                FacadeIssue::new(
                    FacadeIssueSeverity::Error,
                    FacadeIssueCode::ReadManagedFile,
                    Some(relative_path.to_path_buf()),
                    format!(
                        "failed to inspect managed file `{}`: {error}",
                        relative_path.display()
                    ),
                )
                .with_surface(FacadeIssueSurface::ManagedFile),
            );
        },
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use std::fs;

    use tempfile::tempdir;

    use super::*;

    #[test]
    fn missing_managed_files_are_reported() {
        let directory = tempdir().expect("temporary directory");

        let issues = inspect_managed_files(directory.path()).expect("inspect managed files");

        assert!(!issues.is_empty());
        assert!(
            issues
                .iter()
                .all(|issue| issue.code == FacadeIssueCode::MissingManagedFile)
        );
    }

    #[test]
    fn invalid_managed_file_is_reported() {
        let directory = tempdir().expect("temporary directory");

        for template in facade_templates(TemplateScope::Repair) {
            let path = directory.path().join(template.destination);

            if let Some(parent) = path.parent() {
                fs::create_dir_all(parent).expect("create parent directory");
            }

            fs::write(&path, template.source).expect("write managed file");
        }

        fs::write(directory.path().join(".clippy.toml"), "invalid\n")
            .expect("write invalid managed file");

        let issues = inspect_managed_files(directory.path()).expect("inspect managed files");

        assert_eq!(issues.len(), 1);
        assert_eq!(issues[0].code, FacadeIssueCode::InvalidManagedFile);
        assert_eq!(issues[0].path.as_deref(), Some(Path::new(".clippy.toml")));
    }

    #[test]
    fn aligned_managed_files_have_no_issues() {
        let directory = tempdir().expect("temporary directory");

        for template in facade_templates(TemplateScope::Repair) {
            let path = directory.path().join(template.destination);

            if let Some(parent) = path.parent() {
                fs::create_dir_all(parent).expect("create parent directory");
            }

            fs::write(&path, normalized_contents(template.source)).expect("write managed file");
        }

        let issues = inspect_managed_files(directory.path()).expect("inspect managed files");

        assert!(issues.is_empty());
    }
}
