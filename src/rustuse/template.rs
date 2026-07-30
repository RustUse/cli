mod catalog;
mod model;
mod static_file;

pub(crate) use catalog::{facade_template, facade_templates};
pub(crate) use model::{TemplateFile, TemplateKind, TemplateScope};
pub(crate) use static_file::normalized_contents;
