use super::{FacadeTemplateContext, TemplateFile, TemplateKind};

pub(crate) fn render_template(template: &TemplateFile, context: &FacadeTemplateContext) -> String {
    match template.kind {
        TemplateKind::Static => template.source.to_owned(),
        TemplateKind::Dynamic => render_dynamic(template.source, context),
        TemplateKind::Structured => template.source.to_owned(),
    }
}

fn render_dynamic(source: &str, context: &FacadeTemplateContext) -> String {
    source
        .replace("{{package_name}}", &context.package_name)
        .replace("{{crate_ident}}", &context.crate_ident)
        .replace("{{description}}", &context.description)
        .replace("{{repository}}", &context.repository)
        .replace("{{rust_version}}", &context.rust_version)
        .replace("{{edition}}", &context.edition)
}
