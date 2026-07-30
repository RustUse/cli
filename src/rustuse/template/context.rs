#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct FacadeTemplateContext {
    pub package_name: String,
    pub crate_ident: String,
    pub description: String,
    pub repository: String,
    pub rust_version: String,
    pub edition: String,
    pub child_crates: Vec<ChildCrateTemplateContext>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct ChildCrateTemplateContext {
    pub package_name: String,
    pub crate_ident: String,
    pub feature_name: String,
    pub path: String,
    pub version: String,
    pub has_prelude: bool,
}
