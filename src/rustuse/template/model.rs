// src/rustuse/template/model.rs

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum TemplateKind {
    Static,
    // Dynamic,
    // Structured,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum TemplateScope {
    Repair,
    // NewFacade,
    // NewChildCrate,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct TemplateFile {
    pub source: &'static str,
    pub destination: &'static str,
    pub kind: TemplateKind,
    pub scope: TemplateScope,
}
