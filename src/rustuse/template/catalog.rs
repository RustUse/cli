use std::path::Path;

use super::{TemplateFile, TemplateKind, TemplateScope};

const FACADE_TEMPLATES: &[TemplateFile] = &[
    TemplateFile {
        source: include_str!("../../templates/facade/.clippy.toml"),
        destination: ".clippy.toml",
        kind: TemplateKind::Static,
        scope: TemplateScope::Repair,
    },
    TemplateFile {
        source: include_str!("../../templates/facade/.editorconfig"),
        destination: ".editorconfig",
        kind: TemplateKind::Static,
        scope: TemplateScope::Repair,
    },
    TemplateFile {
        source: include_str!("../../templates/facade/.gitattributes"),
        destination: ".gitattributes",
        kind: TemplateKind::Static,
        scope: TemplateScope::Repair,
    },
    TemplateFile {
        source: include_str!("../../templates/facade/.gitleaks.toml"),
        destination: ".gitleaks.toml",
        kind: TemplateKind::Static,
        scope: TemplateScope::Repair,
    },
    TemplateFile {
        source: include_str!("../../templates/facade/.markdownlintignore"),
        destination: ".markdownlintignore",
        kind: TemplateKind::Static,
        scope: TemplateScope::Repair,
    },
    TemplateFile {
        source: include_str!("../../templates/facade/.rustfmt.toml"),
        destination: ".rustfmt.toml",
        kind: TemplateKind::Static,
        scope: TemplateScope::Repair,
    },
    TemplateFile {
        source: include_str!("../../templates/facade/.taplo.toml"),
        destination: ".taplo.toml",
        kind: TemplateKind::Static,
        scope: TemplateScope::Repair,
    },
    TemplateFile {
        source: include_str!("../../templates/facade/.trivyignore"),
        destination: ".trivyignore",
        kind: TemplateKind::Static,
        scope: TemplateScope::Repair,
    },
    TemplateFile {
        source: include_str!("../../templates/facade/deny.toml"),
        destination: "deny.toml",
        kind: TemplateKind::Static,
        scope: TemplateScope::Repair,
    },
    TemplateFile {
        source: include_str!("../../templates/facade/rust-toolchain.toml"),
        destination: "rust-toolchain.toml",
        kind: TemplateKind::Static,
        scope: TemplateScope::Repair,
    },
];

pub(crate) fn facade_templates(
    scope: TemplateScope,
) -> impl Iterator<Item = &'static TemplateFile> {
    FACADE_TEMPLATES
        .iter()
        .filter(move |template| template.scope == scope)
}

pub(crate) fn facade_template(path: &Path, scope: TemplateScope) -> Option<&'static TemplateFile> {
    facade_templates(scope).find(|template| Path::new(template.destination) == path)
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;
    use std::path::Path;

    use super::*;

    #[test]
    fn repair_template_destinations_are_unique() {
        let mut destinations = BTreeSet::new();

        for template in facade_templates(TemplateScope::Repair) {
            assert!(
                destinations.insert(template.destination),
                "duplicate repair template destination: {}",
                template.destination
            );
        }
    }

    #[test]
    fn repair_templates_are_static() {
        for template in facade_templates(TemplateScope::Repair) {
            assert_eq!(template.kind, TemplateKind::Static);
        }
    }

    #[test]
    fn facade_template_finds_registered_path() {
        let template = facade_template(Path::new(".clippy.toml"), TemplateScope::Repair)
            .expect(".clippy.toml should be registered");

        assert_eq!(template.destination, ".clippy.toml");
    }

    #[test]
    fn facade_template_rejects_unknown_path() {
        assert!(facade_template(Path::new("not-managed.txt"), TemplateScope::Repair).is_none());
    }
}
