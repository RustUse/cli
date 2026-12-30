//! Targeted, format-preserving edits. This module only consumes snapshots.
//! It never reads a second version of a manifest from the filesystem.

use anyhow::{Context, Result, bail, ensure};
use toml_edit::{Array, DocumentMut, InlineTable, Item, Table, TableLike, Value};

use crate::rustuse::adapter::crates_io::category_slugs::{
    MAX_CRATES_IO_CATEGORIES, is_valid_category_slug,
};
use crate::rustuse::config::{
    crate_documentation_url, facade_documentation_url, facade_repository_url,
};
use crate::rustuse::facade::issue::ManifestMutation as Edit;
use crate::rustuse::facade::manifest::ManifestFileReport;

mod wiring;

pub(super) struct Inputs<'a> {
    pub facade: &'a str,
    pub report: &'a ManifestFileReport,
    pub reports: &'a [ManifestFileReport],
    /// Edited workspace when processing a child. The root uses its own document.
    pub workspace: Option<&'a DocumentMut>,
    pub has_readme: bool,
    pub include_dependencies: bool,
    pub include_shape: bool,
    pub add_members: bool,
}

pub(super) fn parse(original: &str) -> Result<DocumentMut> {
    let body = original.strip_prefix('\u{feff}').unwrap_or(original);
    let doc = body.parse::<DocumentMut>()?;
    // Refuse lossy round trips (e.g. interleaved dotted keys) before editing.
    ensure!(
        render(&doc, original)? == original,
        "TOML layout would change"
    );
    Ok(doc)
}

pub(super) fn render(doc: &DocumentMut, original: &str) -> Result<String> {
    let mut text = doc.to_string();
    if !original.ends_with('\n') && text.ends_with('\n') {
        text.pop();
    }
    if original.contains("\r\n") {
        text = text.replace('\n', "\r\n");
    }
    if original.starts_with('\u{feff}') {
        text.insert(0, '\u{feff}');
    }
    toml::from_str::<toml::Table>(&text).context("refusing invalid TOML after repair")?;
    Ok(text)
}

impl Inputs<'_> {
    pub(super) fn apply(&self, doc: &mut DocumentMut, edit: &Edit) -> Result<()> {
        match edit {
            Edit::Workspace => {
                ensure!(
                    !doc.contains_key("workspace"),
                    "incompatible workspace value"
                );
                table(doc, &["workspace"])?;
                if !self.include_shape {
                    return Ok(());
                }
                if self.add_members {
                    self.apply(doc, &Edit::Members)?;
                }
                if doc.contains_key("package") {
                    self.apply(doc, &Edit::DefaultMembers)?;
                }
                for part in [
                    Edit::Resolver,
                    Edit::WorkspacePackage,
                    Edit::UnsafeCode,
                    Edit::Clippy,
                ] {
                    self.apply(doc, &part)?;
                }
                if self.include_dependencies {
                    self.apply(doc, &Edit::WorkspaceDependencies)?;
                }
                Ok(())
            },
            Edit::Members => {
                ensure!(
                    self.add_members,
                    "crates/* needs child directories with Cargo.toml files"
                );
                workspace_member(doc, "members", "crates/*")
            },
            Edit::DefaultMembers => workspace_member(doc, "default-members", "."),
            Edit::Resolver => set(doc, &["workspace"], "resolver", "3"),
            Edit::WorkspacePackage => {
                for key in [
                    "authors",
                    "edition",
                    "license",
                    "repository",
                    "rust-version",
                ] {
                    self.apply(doc, &Edit::WorkspaceField(key))?;
                }
                Ok(())
            },
            Edit::WorkspaceField(field) => {
                ensure!(
                    *field != "license"
                        || get(doc, &["workspace", "package", "license-file"]).is_none(),
                    "preserved workspace.package.license-file"
                );
                let value = match *field {
                    "authors" => Value::Array(["RustUse Contributors"].into_iter().collect()),
                    "edition" => "2024".into(),
                    "license" => "MIT OR Apache-2.0".into(),
                    "rust-version" => "1.95.0".into(),
                    "repository" => facade_repository_url(self.facade).into(),
                    _ => bail!("unknown workspace package field {field}"),
                };
                set(doc, &["workspace", "package"], field, value)
            },
            Edit::UnsafeCode => set(
                doc,
                &["workspace", "lints", "rust"],
                "unsafe_code",
                "forbid",
            ),
            Edit::Clippy => create_clippy_lints(doc),
            Edit::DocsRs => set(
                doc,
                &["package", "metadata", "docs", "rs"],
                "all-features",
                true,
            ),
            Edit::Lints => {
                ensure!(
                    get(self.workspace.unwrap_or(doc), &["workspace", "lints"])
                        .is_some_and(Item::is_table_like),
                    "missing workspace lints"
                );
                let lints = table(doc, &["lints"])?;
                ensure!(
                    lints.iter().all(|(k, _)| k == "workspace"),
                    "preserved local lint rules"
                );
                set(doc, &["lints"], "workspace", true)
            },
            Edit::InheritField(field) => self.inherit(doc, field),
            Edit::Publish => insert(doc, &["package"], "publish", true),
            Edit::Readme => {
                ensure!(self.has_readme, "no package README.md to reference");
                insert(doc, &["package"], "readme", "README.md")
            },
            Edit::Documentation | Edit::Homepage => {
                let name = self
                    .report
                    .package_name
                    .as_deref()
                    .context("missing package name")?;
                if *edit == Edit::Documentation {
                    insert(
                        doc,
                        &["package"],
                        "documentation",
                        format!("https://docs.rs/{name}"),
                    )
                } else {
                    let url = if self.workspace.is_some() {
                        crate_documentation_url(self.facade, name)
                    } else {
                        facade_documentation_url(self.facade)
                    };
                    insert(doc, &["package"], "homepage", url)
                }
            },
            Edit::WorkspaceDependencies
            | Edit::AddDependency(_)
            | Edit::DependencyShape(_)
            | Edit::DependencyPath(_)
            | Edit::DependencyVersion(_)
            | Edit::FacadeDependencies
            | Edit::AddFacadeDependency(_)
            | Edit::InheritDependency(_)
            | Edit::Optional(_)
            | Edit::Features
            | Edit::DefaultFeatures
            | Edit::ChildFeature(_)
            | Edit::FullFeature
            | Edit::FullMember(_) => self.wiring(doc, edit),
        }
    }

    fn inherit(&self, doc: &mut DocumentMut, field: &str) -> Result<()> {
        let source = get(
            self.workspace.unwrap_or(doc),
            &["workspace", "package", field],
        )
        .with_context(|| format!("no workspace.package.{field} to inherit"))?;
        if field == "categories" {
            let values = source.as_array().context("invalid workspace categories")?;
            let mut seen = std::collections::BTreeSet::new();
            ensure!(
                (1..=MAX_CRATES_IO_CATEGORIES).contains(&values.len())
                    && values.iter().all(|v| v
                        .as_str()
                        .is_some_and(|s| is_valid_category_slug(s) && seen.insert(s))),
                "invalid workspace categories"
            );
        } else {
            let value = source
                .as_str()
                .filter(|s| !s.trim().is_empty())
                .with_context(|| format!("invalid workspace.package.{field}"))?;
            if let Some(local) = get(doc, &["package", field]) {
                ensure!(
                    local.as_str() == Some(value),
                    "preserved local package.{field}"
                );
            }
            ensure!(
                field != "license" || get(doc, &["package", "license-file"]).is_none(),
                "preserved package.license-file"
            );
        }
        let mut inherited = InlineTable::new();
        inherited.insert("workspace", true.into());
        set(doc, &["package"], field, inherited)
    }
}

fn get<'a>(doc: &'a DocumentMut, keys: &[&str]) -> Option<&'a Item> {
    keys.iter()
        .try_fold(doc.as_item(), |item, key| item.get(*key))
}

/// Create only absent parents. Never convert an existing scalar into a table.
fn table<'a>(doc: &'a mut DocumentMut, keys: &[&str]) -> Result<&'a mut dyn TableLike> {
    let mut item = doc.as_item_mut();
    for (index, key) in keys.iter().enumerate() {
        let inline = item.is_inline_table() || item.as_table().is_some_and(Table::is_dotted);
        let parent = item
            .as_table_like_mut()
            .with_context(|| format!("incompatible table {}", keys.join(".")))?;
        item = parent.entry(key).or_insert_with(|| {
            if inline {
                toml_edit::value(InlineTable::new())
            } else {
                let mut child = Table::new();
                child.set_implicit(index + 1 < keys.len());
                Item::Table(child)
            }
        });
    }
    item.as_table_like_mut()
        .with_context(|| format!("incompatible table {}", keys.join(".")))
}

fn insert(doc: &mut DocumentMut, keys: &[&str], name: &str, value: impl Into<Value>) -> Result<()> {
    let parent = table(doc, keys)?;
    ensure!(
        !parent.contains_key(name),
        "preserved existing {}.{name}",
        keys.join(".")
    );
    parent.insert(name, toml_edit::value(value));
    Ok(())
}

/// Assignment through the existing value retains key spelling, spacing and
/// trailing comments. Replacing a container would discard its interior.
fn set(doc: &mut DocumentMut, keys: &[&str], name: &str, value: impl Into<Value>) -> Result<()> {
    let parent = table(doc, keys)?;
    let mut next = value.into();
    if let Some(old) = parent.get_mut(name) {
        let value = old
            .as_value_mut()
            .filter(|v| !v.is_array() && !v.is_inline_table())
            .with_context(|| format!("preserved structured value {}.{name}", keys.join(".")))?;
        *next.decor_mut() = value.decor().clone();
        *value = next;
    } else {
        parent.insert(name, Item::Value(next));
    }
    Ok(())
}

fn workspace_member(doc: &mut DocumentMut, key: &str, member: &str) -> Result<()> {
    if get(doc, &["workspace", key]).and_then(Item::as_str) == Some(member) {
        let mut array = Array::new();
        array.push(member);
        set(doc, &["workspace"], key, array)
    } else {
        append(doc, &["workspace"], key, member)
    }
}

fn append(doc: &mut DocumentMut, keys: &[&str], name: &str, member: &str) -> Result<()> {
    let parent = table(doc, keys)?;
    let array = parent
        .entry(name)
        .or_insert_with(|| toml_edit::value(Array::new()))
        .as_array_mut()
        .with_context(|| format!("expected array {}.{name}", keys.join(".")))?;
    if !array.iter().any(|v| v.as_str() == Some(member)) {
        append_member(array, member);
    }
    Ok(())
}

// A multiline array stores its final comment either after the last value
// or after its trailing comma. Keep that comment with the original member.
fn append_member(array: &mut Array, member: &str) {
    let last = array.iter().last();
    let trailing = array.trailing_comma() || last.is_none();
    let ending = if trailing {
        array.trailing().as_str()
    } else {
        last.and_then(|v| v.decor().suffix())
            .and_then(|s| s.as_str())
    };
    let Some((comment, closing_indent)) = ending.and_then(|s| s.rsplit_once('\n')) else {
        array.push(member);
        return;
    };
    let indent = last
        .and_then(|v| v.decor().prefix())
        .and_then(|s| s.as_str())
        .and_then(|s| s.rsplit_once('\n'))
        .map(|(_, indent)| indent)
        .filter(|s| s.trim().is_empty())
        .unwrap_or("    ");
    let prefix = format!("{comment}\n{indent}");
    let end = format!("\n{closing_indent}");
    if trailing {
        array.set_trailing(end);
        array.push_formatted(Value::from(member).decorated(prefix, ""));
    } else {
        if let Some(value) = array.iter_mut().last() {
            value.decor_mut().set_suffix("");
        }
        array.push_formatted(Value::from(member).decorated(prefix, end));
    }
}

fn create_clippy_lints(doc: &mut DocumentMut) -> Result<()> {
    let lints = table(doc, &["workspace", "lints", "clippy"])?;
    for name in ["all", "cargo", "nursery", "pedantic"] {
        let mut lint = InlineTable::new();
        lint.insert("level", "warn".into());
        lint.insert("priority", (-1).into());
        lints.insert(name, toml_edit::value(lint));
    }
    for (name, level) in [
        ("derivable_impls", "allow"),
        ("doc_markdown", "allow"),
        ("expect_used", "warn"),
        ("missing_const_for_fn", "allow"),
        ("missing_errors_doc", "allow"),
        ("module_name_repetitions", "allow"),
        ("multiple_crate_versions", "allow"),
        ("must_use_candidate", "allow"),
        ("return_self_not_must_use", "allow"),
        ("todo", "deny"),
        ("unimplemented", "deny"),
        ("unwrap_used", "warn"),
    ] {
        lints.insert(name, toml_edit::value(level));
    }
    Ok(())
}
