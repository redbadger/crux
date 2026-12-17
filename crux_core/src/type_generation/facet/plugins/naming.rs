//! How the plugins spell a name for the module in which they use it.

use std::collections::BTreeMap;

use facet_generate::{
    generation::{CodeGeneratorConfig, plugin::Requalify},
    reflection::format::{
        Format, FormatHolder as _, Named, Namespace, QualifiedTypeName, VariantFormat,
    },
};
use heck::ToLowerCamelCase;

/// Whether the module that `config` describes is the module of `namespace`.
pub fn generates_namespace(config: &CodeGeneratorConfig, namespace: &Namespace) -> bool {
    config.generates(&QualifiedTypeName {
        namespace: namespace.clone(),
        name: String::new(),
    })
}

/// Returns `name`, a type declared in `namespace`, spelled so that it resolves
/// in the module that `config` describes.
///
/// In the module of `namespace` itself, the name needs no qualifier. In any
/// other module, it is qualified the way `Language` qualifies a type from
/// `namespace`, for example `Feature.EffectHandler` in Swift. `render` is the
/// `render_type` function of `Language`.
pub fn qualify_for_namespace<Language: Requalify>(
    name: &str,
    namespace: &Namespace,
    config: &CodeGeneratorConfig,
    render: impl FnOnce(&Format, &CodeGeneratorConfig) -> String,
) -> String {
    if generates_namespace(config, namespace) {
        return name.to_string();
    }
    let name = QualifiedTypeName {
        namespace: namespace.clone(),
        name: name.to_string(),
    };
    render(
        &Format::TypeName(Language::requalify(config, &name)),
        config,
    )
}

/// Respells each type name in `variants` for the module that `config`
/// describes, as the generator respells the types of that module.
pub fn requalify_variants<Language: Requalify>(
    config: &CodeGeneratorConfig,
    variants: &mut BTreeMap<u32, Named<VariantFormat>>,
) {
    for variant in variants.values_mut() {
        variant.visit_mut(&mut |format| {
            if let Format::TypeName(name) = format {
                *name = Language::requalify(config, name);
            }
        });
    }
}

/// The lower-camel-cased form the Kotlin, Swift and TypeScript emitters use
/// for a member derived from a type or variant name.
pub fn lower_camel(name: &str) -> String {
    name.to_lower_camel_case()
}
