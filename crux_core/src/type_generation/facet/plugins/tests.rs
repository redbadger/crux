//! Snapshots of what the two plugins add to a generated module.
//!
//! Only the plugin hooks are exercised — the rest of the module is
//! facet-generate's and has its own tests — so the snapshots stay readable and
//! only move when we change what Crux emits.

// The fixture types exist only to be reflected, so their payloads are never
// read from Rust.
#![allow(dead_code)]

use facet::Facet;
use facet_generate::{
    Registry,
    generation::{
        CodeGeneratorConfig, Container,
        csharp::CSharp,
        indent::{IndentConfig, IndentedWriter},
        kotlin::Kotlin,
        plugin::{CompanionFile, EmitContext, EmitterPlugin},
        swift::Swift,
        typescript::TypeScript,
    },
    reflection::format::{Format, FormatHolder as _, Namespace, QualifiedTypeName},
};

use super::{
    CorePlugin, EffectHandlerPlugin, OperationKindPlugin, Requalify, RequestSite, output_types,
};
use crate::{
    OperationKind,
    capability::Operation,
    // The `render` flag is a `TypeId` comparison with the real operation, so
    // the fixture has to use the real one too.
    render::RenderOperation,
    type_generation::facet::{
        AppMeta, BoltFfi, EffectMeta, EffectVariantMeta, ExternalPackage, PackageLocation,
        TypeRegistry,
    },
};

// ---------------------------------------------------------------------------
// A fixture effect covering all four shapes a variant can have
// ---------------------------------------------------------------------------

/// Fetch `url`.
///
/// The handler method for this operation carries this doc, in each language.
#[derive(Facet)]
struct HttpRequest {
    url: String,
}

impl Operation for HttpRequest {
    type Output = HttpResult;
    const KIND: Option<OperationKind> = Some(OperationKind::Request);
}

#[derive(Facet)]
#[repr(C)]
enum HttpResult {
    Ok(u16),
    Err(String),
}

/// Receive a message each time one arrives.
#[derive(Facet)]
struct Subscribe;

impl Operation for Subscribe {
    type Output = Message;
    const KIND: Option<OperationKind> = Some(OperationKind::Stream);
}

#[derive(Facet)]
struct Message {
    body: Vec<u8>,
}

#[derive(Facet)]
struct LegacyOperation;

impl Operation for LegacyOperation {
    type Output = Message;
}

#[derive(Facet)]
#[repr(C)]
#[facet(rename = "Effect")]
enum EffectFfi {
    Render(RenderOperation),
    Http(HttpRequest),
    Subscribe(Subscribe),
    Legacy(LegacyOperation),
}

/// The `Request` of the bridge, with the same name and shape. The plugins
/// write `Core` and the `dispatch(request)` entry point after it.
#[derive(Facet)]
struct Request<E> {
    id: u32,
    effect: E,
}

/// The generated `Core` names the app's event and view model, so the fixture
/// has both — the event as an enum, so `enum_type_names` is exercised.
#[derive(Facet)]
#[repr(C)]
enum Event {
    Increment,
    Say(String),
}

#[derive(Facet)]
struct ViewModel {
    count: u32,
}

/// Register the fixture and hand back everything the plugins need.
fn fixture() -> (Registry, Vec<EffectMeta>) {
    let mut registry = TypeRegistry::new();
    registry
        .register_type::<EffectFfi>()
        .expect("should register the effect")
        .register_type::<Request<EffectFfi>>()
        .expect("should register the request")
        .register_type::<HttpResult>()
        .expect("should register the request output")
        .register_type::<Message>()
        .expect("should register the stream output")
        .register_type::<Event>()
        .expect("should register the event")
        .register_type::<ViewModel>()
        .expect("should register the view model");
    registry
        .register_root_effect::<EffectFfi>()
        .expect("should start recording the effect")
        .variant::<RenderOperation>("Render")
        .expect("Render")
        .variant::<HttpRequest>("Http")
        .expect("Http")
        .variant::<Subscribe>("Subscribe")
        .expect("Subscribe")
        .variant::<LegacyOperation>("Legacy")
        .expect("Legacy")
        .finish();

    let generator = registry.build().expect("should build the registry");
    let effects = generator.effects().to_vec();

    (generator.registry(), effects)
}

/// Where the plugins write what names `Request`, for a fixture.
fn site_of(registry: &Registry, effects: &[EffectMeta]) -> RequestSite {
    let request = registry
        .keys()
        .find(|key| key.name == "Request")
        .expect("the registry should contain the request")
        .clone();
    let format = registry
        .get(&effects[0].effect)
        .expect("the registry should contain the effect")
        .clone();
    RequestSite {
        request,
        effect: effects[0].effect.clone(),
        format,
    }
}

/// The registry names of the fixture's event and view model.
fn app_meta(registry: &Registry) -> AppMeta {
    let named = |name: &str| {
        registry
            .keys()
            .find(|key| key.name == name)
            .unwrap_or_else(|| panic!("the registry should contain {name}"))
            .clone()
    };

    AppMeta {
        event: named("Event"),
        view_model: named("ViewModel"),
    }
}

/// What the generator does to a module's registry before it emits it: every
/// reference is respelled for `Language`, and the enum names the config looks up are
/// respelled with them. The keys stay in registry spelling.
fn respell<Language: Requalify>(registry: &Registry, config: &mut CodeGeneratorConfig) -> Registry {
    Language::requalify_enums(config, registry);

    let mut registry = registry.clone();
    for format in registry.values_mut() {
        format.visit_mut(&mut |format| {
            if let Format::TypeName(name) = format {
                *name = Language::requalify(config, name);
            }
        });
    }
    registry
}

/// The signature of a plugin hook that [`emit`] runs.
type Hook<'h> = dyn Fn(
        &mut IndentedWriter<&mut Vec<u8>>,
        &EmitContext<'_>,
        &[EffectMeta],
        &AppMeta,
        &RequestSite,
    ) -> std::io::Result<()>
    + 'h;

/// Run one plugin hook over the fixture effect and then over `Request`, as
/// `Language`'s generator would call it, and return what it wrote.
fn emit<Language: Requalify>(hook: &Hook<'_>) -> String {
    emit_from::<Language>(fixture(), hook)
}

/// [`emit`] for a fixture other than the default one. The registry must
/// contain `Event`, `ViewModel`, `Request` and the first effect of the
/// fixture.
fn emit_from<Language: Requalify>(
    (registry, effects): (Registry, Vec<EffectMeta>),
    hook: &Hook<'_>,
) -> String {
    let mut config = CodeGeneratorConfig::new("Shared".to_string());
    config.update_from(&registry);
    let app = app_meta(&registry);
    let site = site_of(&registry, &effects);
    let registry = respell::<Language>(&registry, &mut config);

    let mut buffer = Vec::new();
    {
        let mut w = IndentedWriter::new(&mut buffer, IndentConfig::Space(4));
        for container in [&effects[0].effect, &site.request] {
            let (name, format) = registry
                .iter()
                .find(|(name, _)| *name == container)
                .expect("the registry should contain the container");
            let container = Container::from((name, format));
            let ctx = EmitContext::top_level(&container, &config);
            hook(&mut w, &ctx, &effects, &app, &site).expect("the plugin should write");
        }
    }
    String::from_utf8(buffer).expect("the plugin should write valid UTF-8")
}

fn operation_kind<Language: Requalify>() -> String
where
    OperationKindPlugin: EmitterPlugin<Language>,
{
    emit::<Language>(&|w, ctx, effects, _app, _site| {
        let plugin = OperationKindPlugin::new(&effects.to_vec().into());
        EmitterPlugin::<Language>::type_body(&plugin, w, ctx)?;
        EmitterPlugin::<Language>::after_type(&plugin, w, ctx)
    })
}

fn handler<Language: Requalify>() -> String
where
    EffectHandlerPlugin: EmitterPlugin<Language>,
{
    emit::<Language>(&|w, ctx, effects, _app, site| {
        let plugin = EffectHandlerPlugin::new(&effects.to_vec().into(), Some(site.clone()));
        EmitterPlugin::<Language>::after_type(&plugin, w, ctx)
    })
}

fn core<Language: Requalify>() -> String
where
    CorePlugin: EmitterPlugin<Language>,
{
    emit::<Language>(&|w, ctx, effects, app, site| {
        let plugin = CorePlugin::new(&effects.to_vec().into(), site.clone(), app.clone(), None);
        EmitterPlugin::<Language>::after_type(&plugin, w, ctx)
    })
}

/// The bridge configuration the `_with_boltffi` fixtures use: every language
/// named, laid out the way `boltffi pack` lays them out.
fn boltffi() -> BoltFfi {
    BoltFfi::new()
        .swift("Shared")
        .kotlin()
        .typescript("shared", PackageLocation::Path("../pkg".to_string()))
        .csharp()
}

fn core_with_boltffi<Language: Requalify>() -> String
where
    CorePlugin: EmitterPlugin<Language>,
{
    emit::<Language>(&|w, ctx, effects, app, site| {
        let plugin = CorePlugin::new(
            &effects.to_vec().into(),
            site.clone(),
            app.clone(),
            Some(boltffi()),
        );
        EmitterPlugin::<Language>::after_type(&plugin, w, ctx)
    })
}

/// The one companion file the plugin asks for, as the plugin writes it — the
/// module header the generator prepends is facet-generate's business, and has
/// its own tests there.
fn companion<Language>(ffi: BoltFfi) -> CompanionFile
where
    CorePlugin: EmitterPlugin<Language>,
{
    let (registry, effects) = fixture();
    let mut config = CodeGeneratorConfig::new("Shared".to_string());
    config.update_from(&registry);
    let app = app_meta(&registry);

    let site = site_of(&registry, &effects);
    let plugin = CorePlugin::new(&effects.into(), site, app, Some(ffi));
    let mut files = EmitterPlugin::<Language>::companion_files(&plugin, &config);

    assert_eq!(files.len(), 1, "expected exactly one companion file");
    files.remove(0)
}

// ---------------------------------------------------------------------------
// Operation kind
// ---------------------------------------------------------------------------

#[test]
fn operation_kind_swift() {
    insta::assert_snapshot!(operation_kind::<Swift>());
}

#[test]
fn operation_kind_kotlin() {
    insta::assert_snapshot!(operation_kind::<Kotlin>());
}

#[test]
fn operation_kind_typescript() {
    insta::assert_snapshot!(operation_kind::<TypeScript>());
}

#[test]
fn operation_kind_csharp() {
    insta::assert_snapshot!(operation_kind::<CSharp>());
}

// ---------------------------------------------------------------------------
// Effect handler
// ---------------------------------------------------------------------------

#[test]
fn handler_swift() {
    insta::assert_snapshot!(handler::<Swift>());
}

#[test]
fn handler_kotlin() {
    insta::assert_snapshot!(handler::<Kotlin>());
}

#[test]
fn handler_typescript() {
    insta::assert_snapshot!(handler::<TypeScript>());
}

#[test]
fn handler_csharp() {
    insta::assert_snapshot!(handler::<CSharp>());
}

// ---------------------------------------------------------------------------
// Core
// ---------------------------------------------------------------------------

#[test]
fn core_swift() {
    insta::assert_snapshot!(core::<Swift>());
}

#[test]
fn core_kotlin() {
    insta::assert_snapshot!(core::<Kotlin>());
}

#[test]
fn core_typescript() {
    insta::assert_snapshot!(core::<TypeScript>());
}

#[test]
fn core_csharp() {
    insta::assert_snapshot!(core::<CSharp>());
}

// ---------------------------------------------------------------------------
// Core, bridged to the BoltFFI bindings
// ---------------------------------------------------------------------------

#[test]
fn core_swift_with_boltffi() {
    insta::assert_snapshot!(core_with_boltffi::<Swift>());
}

#[test]
fn core_kotlin_with_boltffi() {
    insta::assert_snapshot!(core_with_boltffi::<Kotlin>());
}

#[test]
fn core_typescript_with_boltffi() {
    insta::assert_snapshot!(core_with_boltffi::<TypeScript>());
}

#[test]
fn core_csharp_with_boltffi() {
    insta::assert_snapshot!(core_with_boltffi::<CSharp>());
}

#[test]
fn ffi_bridge_swift() {
    let file = companion::<Swift>(boltffi());

    assert_eq!(file.file_name, "FfiBridge.swift");
    assert_eq!(file.imports, vec!["Foundation", "Shared"]);
    insta::assert_snapshot!(file.contents);
}

#[test]
fn ffi_bridge_kotlin() {
    let file = companion::<Kotlin>(boltffi());

    assert_eq!(file.file_name, "FfiBridge.kt");
    // `CoreFfi` is generated into the package the types are generated into.
    assert!(
        file.imports.is_empty(),
        "unexpected imports: {:?}",
        file.imports
    );
    insta::assert_snapshot!(file.contents);
}

#[test]
fn ffi_bridge_csharp() {
    let file = companion::<CSharp>(boltffi());

    assert_eq!(file.file_name, "FfiBridge.cs");
    assert!(
        file.imports.is_empty(),
        "unexpected imports: {:?}",
        file.imports
    );
    insta::assert_snapshot!(file.contents);
}

/// The config of the module generated for namespace `Feature`, as
/// facet-generate's module split makes it: named after the namespace, nested
/// under the package, and saying which namespace it generates.
fn namespaced_config(registry: &Registry) -> CodeGeneratorConfig {
    let mut config = CodeGeneratorConfig::new("Feature".to_string())
        .with_parent("Shared")
        .with_namespace(Namespace::Named("Feature".to_string()));
    config.update_from(registry);
    config
}

/// A type in a namespace is generated into a module of its own, and every
/// module's plugins are asked for their imports and companion files. Only the
/// module that generates the effect has a `Core`, and `FfiBridge` names
/// `CoreBridge`, which is declared there and nowhere else. A companion file in
/// another module would therefore not compile.
#[test]
fn a_namespaced_module_gets_no_bridge_and_no_imports() {
    let (registry, effects) = fixture();
    let config = namespaced_config(&registry);
    let app = app_meta(&registry);

    let plugin = CorePlugin::new(
        &effects.clone().into(),
        site_of(&registry, &effects),
        app,
        Some(boltffi()),
    );

    assert!(EmitterPlugin::<Swift>::companion_files(&plugin, &config).is_empty());
    assert!(EmitterPlugin::<Kotlin>::companion_files(&plugin, &config).is_empty());
    assert!(EmitterPlugin::<CSharp>::companion_files(&plugin, &config).is_empty());
    assert_eq!(
        EmitterPlugin::<Swift>::imports(&plugin, &config),
        Vec::<String>::new()
    );
    assert_eq!(
        EmitterPlugin::<Kotlin>::imports(&plugin, &config),
        Vec::<String>::new()
    );
    assert_eq!(
        EmitterPlugin::<CSharp>::imports(&plugin, &config),
        Vec::<String>::new()
    );
    assert_eq!(
        EmitterPlugin::<TypeScript>::imports(&plugin, &config),
        Vec::<String>::new()
    );
    // Every module is an SPM target of its own, and only the app's names the
    // bridge — so only its target needs the edge to the FFI package.
    assert_eq!(
        EmitterPlugin::<Swift>::target_dependencies(&plugin, &config),
        Vec::<String>::new()
    );

    // The module of `Request` does get them.
    let mut root = CodeGeneratorConfig::new("Shared".to_string());
    root.update_from(&registry);
    assert_eq!(emitting_modules(&plugin, &[&root, &config]), vec!["Shared"]);
}

/// The app's own module still gets all of it, which is what the assertions
/// above would otherwise be satisfied by a plugin that emitted nothing at all.
#[test]
fn the_app_module_gets_the_bridge_and_the_target_edge() {
    let (registry, effects) = fixture();
    let mut config = CodeGeneratorConfig::new("Shared".to_string());
    config.update_from(&registry);
    let app = app_meta(&registry);

    let plugin = CorePlugin::new(
        &effects.clone().into(),
        site_of(&registry, &effects),
        app,
        Some(boltffi()),
    );

    assert_eq!(
        EmitterPlugin::<Swift>::companion_files(&plugin, &config).len(),
        1
    );
    assert_eq!(
        EmitterPlugin::<Swift>::target_dependencies(&plugin, &config),
        vec![r#".product(name: "Shared", package: "Shared")"#.to_string()]
    );
}

/// The module that gets `Core` is the module of `Request`, which is ROOT also
/// when the effect is in a namespace. With the effect in namespace `Feature`,
/// the `Feature` module gets no bridge, no imports and no target edge, and
/// the root module gets all three.
#[test]
fn a_namespaced_effect_keeps_the_bridge_in_the_module_of_request() {
    let (registry, effects) = fixture();
    let mut site = site_of(&registry, &effects);
    let mut effects = effects;
    let feature = QualifiedTypeName::namespaced("Feature".to_string(), "Effect".to_string());
    effects[0].effect = feature.clone();
    site.effect = feature;
    let app = app_meta(&registry);
    let plugin = CorePlugin::new(&effects.into(), site, app, Some(boltffi()));

    let feature = namespaced_config(&registry);

    assert!(EmitterPlugin::<Swift>::companion_files(&plugin, &feature).is_empty());
    assert!(EmitterPlugin::<Kotlin>::companion_files(&plugin, &feature).is_empty());
    assert!(EmitterPlugin::<CSharp>::companion_files(&plugin, &feature).is_empty());
    assert_eq!(
        EmitterPlugin::<Swift>::imports(&plugin, &feature),
        Vec::<String>::new()
    );
    assert_eq!(
        EmitterPlugin::<Kotlin>::imports(&plugin, &feature),
        Vec::<String>::new()
    );
    assert_eq!(
        EmitterPlugin::<CSharp>::imports(&plugin, &feature),
        Vec::<String>::new()
    );
    assert_eq!(
        EmitterPlugin::<TypeScript>::imports(&plugin, &feature),
        Vec::<String>::new()
    );
    assert_eq!(
        EmitterPlugin::<Swift>::target_dependencies(&plugin, &feature),
        Vec::<String>::new()
    );

    let mut root = CodeGeneratorConfig::new("Shared".to_string());
    root.update_from(&registry);

    assert_eq!(
        EmitterPlugin::<Swift>::companion_files(&plugin, &root).len(),
        1
    );
    assert_eq!(
        EmitterPlugin::<Kotlin>::companion_files(&plugin, &root).len(),
        1
    );
    assert_eq!(
        EmitterPlugin::<CSharp>::companion_files(&plugin, &root).len(),
        1
    );
    assert_eq!(
        EmitterPlugin::<Swift>::imports(&plugin, &root),
        vec!["Observation".to_string()]
    );
    // The handler in `Feature` imports the serializer into its own module,
    // so `Core` imports it into ROOT.
    let typescript = EmitterPlugin::<TypeScript>::imports(&plugin, &root);
    assert!(
        typescript
            .iter()
            .any(|import| import == r#"import * as boltffi from "shared";"#)
    );
    assert!(
        typescript
            .iter()
            .any(|import| import == r#"import { BincodeSerializer } from "./bincode";"#),
        "{typescript:?}"
    );
    assert_eq!(
        EmitterPlugin::<Swift>::target_dependencies(&plugin, &root),
        vec![r#".product(name: "Shared", package: "Shared")"#.to_string()]
    );

    assert_eq!(
        emitting_modules(&plugin, &[&root, &feature]),
        vec!["Shared"]
    );
}

/// The names of the modules, among `configs`, that get a `FfiBridge` file.
fn emitting_modules(plugin: &CorePlugin, configs: &[&CodeGeneratorConfig]) -> Vec<String> {
    configs
        .iter()
        .filter(|config| !EmitterPlugin::<Swift>::companion_files(plugin, config).is_empty())
        .map(|config| config.module_name().to_string())
        .collect()
}

/// TypeScript emits one file per module, so there is no companion — the bridge
/// is in the module, and the package is imported wholesale because the
/// `initialized` promise is not in its type declarations.
#[test]
fn typescript_has_no_companion_and_imports_the_package() {
    let (registry, effects) = fixture();
    let mut config = CodeGeneratorConfig::new("Shared".to_string());
    config.update_from(&registry);
    let app = app_meta(&registry);

    let plugin = CorePlugin::new(
        &effects.clone().into(),
        site_of(&registry, &effects),
        app,
        Some(boltffi()),
    );

    assert!(EmitterPlugin::<TypeScript>::companion_files(&plugin, &config).is_empty());
    assert!(
        EmitterPlugin::<TypeScript>::imports(&plugin, &config)
            .iter()
            .any(|import| import == r#"import * as boltffi from "shared";"#)
    );
    assert_eq!(
        EmitterPlugin::<TypeScript>::manifest_dependencies(&plugin),
        vec![r#""shared": "file:../pkg""#.to_string()]
    );
}

/// Swift is the only language where the generated package grows an edge: a
/// package dependency and a product on the target.
#[test]
fn swift_depends_on_the_package_the_bindings_are_in() {
    let (registry, effects) = fixture();
    let app = app_meta(&registry);
    let effects: std::sync::Arc<[EffectMeta]> = effects.into();

    let config = CodeGeneratorConfig::new("Shared".to_string());

    let plugin = CorePlugin::new(
        &effects,
        site_of(&registry, &effects),
        app.clone(),
        Some(boltffi()),
    );
    assert_eq!(
        EmitterPlugin::<Swift>::manifest_dependencies(&plugin),
        vec![r#".package(path: "../Shared")"#.to_string()]
    );
    assert_eq!(
        EmitterPlugin::<Swift>::target_dependencies(&plugin, &config),
        vec![r#".product(name: "Shared", package: "Shared")"#.to_string()]
    );

    // SPM names the package by the last component of the path, whatever the
    // module is called.
    let ffi = BoltFfi::new().swift_package("Shared", "SharedLib", "../generated/Shared");
    let plugin = CorePlugin::new(&effects, site_of(&registry, &effects), app, Some(ffi));
    assert_eq!(
        EmitterPlugin::<Swift>::manifest_dependencies(&plugin),
        vec![r#".package(path: "../generated/Shared")"#.to_string()]
    );
    assert_eq!(
        EmitterPlugin::<Swift>::target_dependencies(&plugin, &config),
        vec![r#".product(name: "SharedLib", package: "Shared")"#.to_string()]
    );
}

/// Bindings generated into another package have to be imported by name.
#[test]
fn kotlin_ffi_bridge_imports_a_foreign_package() {
    let file = companion::<Kotlin>(BoltFfi::new().kotlin_package("com.example.ffi"));

    assert_eq!(file.imports, vec!["import com.example.ffi.CoreFfi"]);

    // Naming the package the types are generated into is not a foreign
    // package, so it needs no import.
    let file = companion::<Kotlin>(BoltFfi::new().kotlin_package("Shared"));
    assert!(
        file.imports.is_empty(),
        "unexpected imports: {:?}",
        file.imports
    );
}

#[test]
fn csharp_ffi_bridge_uses_a_foreign_namespace() {
    let file = companion::<CSharp>(BoltFfi::new().csharp_namespace("Example.Ffi"));

    assert_eq!(file.imports, vec!["using Example.Ffi;"]);

    let file = companion::<CSharp>(BoltFfi::new().csharp_namespace("Shared"));
    assert!(
        file.imports.is_empty(),
        "unexpected imports: {:?}",
        file.imports
    );
}

/// The class name is threaded through every language, so a Rust type that is
/// not called `CoreFfi` still bridges.
#[test]
fn boltffi_class_can_be_renamed() {
    let ffi = boltffi().class("MyCore");

    assert!(
        companion::<Swift>(ffi.clone())
            .contents
            .contains("private let ffi = Shared.MyCore()")
    );
    assert!(
        companion::<Kotlin>(ffi.clone())
            .contents
            .contains("class FfiBridge(private val ffi: MyCore = MyCore()) :")
    );
    assert!(
        companion::<CSharp>(ffi.clone())
            .contents
            .contains("private readonly MyCore _ffi = new();")
    );

    // TypeScript has no companion, so read it out of the module instead.
    let typescript = emit::<TypeScript>(&|w, ctx, effects, app, site| {
        let plugin = CorePlugin::new(
            &effects.to_vec().into(),
            site.clone(),
            app.clone(),
            Some(ffi.clone()),
        );
        EmitterPlugin::<TypeScript>::after_type(&plugin, w, ctx)
    });
    assert!(typescript.contains("private readonly ffi = boltffi.MyCore.new();"));
}

/// A language left unnamed keeps today's output: no bridge, no constructor, no
/// dependency.
#[test]
fn an_unnamed_language_gets_no_bridge() {
    let (registry, effects) = fixture();
    let mut config = CodeGeneratorConfig::new("Shared".to_string());
    config.update_from(&registry);
    let app = app_meta(&registry);

    // Swift only.
    let plugin = CorePlugin::new(
        &effects.clone().into(),
        site_of(&registry, &effects),
        app,
        Some(BoltFfi::new().swift("Shared")),
    );

    assert!(EmitterPlugin::<Kotlin>::companion_files(&plugin, &config).is_empty());
    assert!(EmitterPlugin::<CSharp>::companion_files(&plugin, &config).is_empty());
    assert_eq!(
        EmitterPlugin::<TypeScript>::manifest_dependencies(&plugin),
        Vec::<String>::new()
    );
    assert!(!EmitterPlugin::<Swift>::companion_files(&plugin, &config).is_empty());
}

/// The `TypeId` comparison in `EffectBuilder::variant` is easy to get wrong in
/// a way nothing else notices, so check the flag directly.
#[test]
fn a_render_variant_is_recorded() {
    let (_registry, effects) = fixture();
    let flags: Vec<_> = effects[0]
        .variants
        .iter()
        .map(|variant| (variant.ident.as_str(), variant.render))
        .collect();

    assert_eq!(
        flags,
        vec![
            ("Render", true),
            ("Http", false),
            ("Subscribe", false),
            ("Legacy", false),
        ]
    );
}

/// `Core` exists to own the view loop, so an effect with nothing to render
/// gets none.
#[test]
fn no_core_is_emitted_without_a_render_variant() {
    let (registry, mut effects) = fixture();
    let mut site = site_of(&registry, &effects);
    effects[0].variants.retain(|variant| !variant.render);
    // The registry still has four variants, so drop the same one from the
    // format the plugin sees.
    let facet_generate::reflection::format::ContainerFormat::Enum(variants, _, _) =
        &mut site.format
    else {
        panic!("the effect should be an enum");
    };
    variants.remove(&0);
    let mut config = CodeGeneratorConfig::new("Shared".to_string());
    config.update_from(&registry);
    let app = app_meta(&registry);

    let (name, format) = registry
        .iter()
        .find(|(name, _)| name.name == "Request")
        .expect("the registry should contain the request");
    let container = Container::from((name, format));
    let ctx = EmitContext::top_level(&container, &config);

    let mut buffer = Vec::new();
    {
        let mut w = IndentedWriter::new(&mut buffer, IndentConfig::Space(4));
        let plugin = CorePlugin::new(&effects.into(), site, app, None);
        EmitterPlugin::<Swift>::after_type(&plugin, &mut w, &ctx).expect("should write nothing");
    }

    assert!(buffer.is_empty(), "expected nothing, got {buffer:?}");
}

/// TypeScript imports are written verbatim, so the serializer is asked for
/// only when the handler plugin has not already asked for it.
#[test]
fn typescript_imports_the_serializer_only_when_the_handler_does_not() {
    let (registry, effects) = fixture();
    let mut config = CodeGeneratorConfig::new("Shared".to_string());
    config.update_from(&registry);
    let app = app_meta(&registry);

    // The fixture has a request and a stream, so the handler serializes.
    let plugin = CorePlugin::new(
        &effects.clone().into(),
        site_of(&registry, &effects),
        app.clone(),
        None,
    );
    assert_eq!(
        EmitterPlugin::<TypeScript>::imports(&plugin, &config),
        vec![r#"import { BincodeDeserializer } from "./bincode";"#.to_string()]
    );

    // With only notifications left, nothing else imports the serializer.
    let mut notifications = effects;
    notifications[0]
        .variants
        .retain(|variant| variant.kind == Some(OperationKind::Notify));
    let plugin = CorePlugin::new(
        &notifications.clone().into(),
        site_of(&registry, &notifications),
        app,
        None,
    );
    assert_eq!(
        EmitterPlugin::<TypeScript>::imports(&plugin, &config),
        vec![
            r#"import { BincodeDeserializer } from "./bincode";"#.to_string(),
            r#"import { BincodeSerializer } from "./bincode";"#.to_string(),
        ]
    );
}

/// `Core` is the only generated type that is `@Observable` / raises
/// `PropertyChanged`, so the frameworks those live in are imported only when it
/// is emitted.
#[test]
fn observation_is_imported_only_when_a_core_is_emitted() {
    let (registry, effects) = fixture();
    let mut config = CodeGeneratorConfig::new("Shared".to_string());
    config.update_from(&registry);
    let app = app_meta(&registry);

    let plugin = CorePlugin::new(
        &effects.clone().into(),
        site_of(&registry, &effects),
        app.clone(),
        None,
    );
    assert_eq!(
        EmitterPlugin::<Swift>::imports(&plugin, &config),
        vec!["Observation".to_string()]
    );
    assert_eq!(
        EmitterPlugin::<CSharp>::imports(&plugin, &config),
        vec!["using System.ComponentModel;".to_string()]
    );

    let mut without_render = effects;
    without_render[0].variants.retain(|variant| !variant.render);
    let plugin = CorePlugin::new(
        &without_render.clone().into(),
        site_of(&registry, &without_render),
        app,
        None,
    );
    assert_eq!(
        EmitterPlugin::<Swift>::imports(&plugin, &config),
        Vec::<String>::new()
    );
    assert_eq!(
        EmitterPlugin::<CSharp>::imports(&plugin, &config),
        Vec::<String>::new()
    );
}

/// `Core` is the only thing in the generated Kotlin that needs coroutines, so
/// the imports come and go with it.
#[test]
fn kotlin_imports_coroutines_only_when_it_emits_a_core() {
    let (registry, effects) = fixture();
    let mut config = CodeGeneratorConfig::new("Shared".to_string());
    config.update_from(&registry);
    let app = app_meta(&registry);

    let plugin = CorePlugin::new(
        &effects.clone().into(),
        site_of(&registry, &effects),
        app.clone(),
        None,
    );
    assert!(
        EmitterPlugin::<Kotlin>::imports(&plugin, &config)
            .iter()
            .any(|import| import == "import kotlinx.coroutines.flow.StateFlow")
    );

    let mut without_render = effects;
    without_render[0].variants.retain(|variant| !variant.render);
    let plugin = CorePlugin::new(
        &without_render.clone().into(),
        site_of(&registry, &without_render),
        app,
        None,
    );
    assert_eq!(
        EmitterPlugin::<Kotlin>::imports(&plugin, &config),
        Vec::<String>::new()
    );
}

// ---------------------------------------------------------------------------
// The plugins keep out of the way of everything else
// ---------------------------------------------------------------------------

#[test]
fn nothing_is_emitted_for_a_type_that_is_not_the_effect() {
    let (registry, effects) = fixture();
    let mut config = CodeGeneratorConfig::new("Shared".to_string());
    config.update_from(&registry);

    let app = app_meta(&registry);

    let (name, format) = registry
        .iter()
        .find(|(name, _)| name.name == "HttpResult")
        .expect("the registry should contain the output type");
    let container = Container::from((name, format));
    let ctx = EmitContext::top_level(&container, &config);

    let effects: std::sync::Arc<[EffectMeta]> = effects.into();
    let mut buffer = Vec::new();
    {
        let mut w = IndentedWriter::new(&mut buffer, IndentConfig::Space(4));
        EmitterPlugin::<Swift>::after_type(&OperationKindPlugin::new(&effects), &mut w, &ctx)
            .expect("should write nothing");
        let site = site_of(&registry, &effects);
        let handler = EffectHandlerPlugin::new(&effects, Some(site.clone()));
        EmitterPlugin::<Swift>::after_type(&handler, &mut w, &ctx).expect("should write nothing");
        let core = CorePlugin::new(&effects, site, app, None);
        EmitterPlugin::<Swift>::after_type(&core, &mut w, &ctx).expect("should write nothing");
    }

    assert!(buffer.is_empty(), "expected nothing, got {buffer:?}");
}

// ---------------------------------------------------------------------------
// The types the plugins declare they name
// ---------------------------------------------------------------------------

fn kit_presence() -> QualifiedTypeName {
    QualifiedTypeName::namespaced("kit".to_string(), "Presence".to_string())
}

/// Every type inside an output is named, once, and a notification's is not.
#[test]
fn output_types_are_every_type_inside_each_output() {
    let message = QualifiedTypeName::root("Message".to_string());
    let variant = |kind, output| EffectVariantMeta {
        index: 0,
        ident: String::new(),
        kind: Some(kind),
        output: Some(output),
        render: false,
        doc: Vec::new(),
        nested: None,
    };
    let effect = EffectMeta {
        effect: QualifiedTypeName::root("Effect".to_string()),
        variants: vec![
            variant(
                OperationKind::Request,
                Format::Option(Box::new(Format::TypeName(kit_presence()))),
            ),
            variant(
                OperationKind::Stream,
                Format::Seq(Box::new(Format::TypeName(message.clone()))),
            ),
            variant(OperationKind::Request, Format::TypeName(kit_presence())),
            variant(
                OperationKind::Notify,
                Format::TypeName(QualifiedTypeName::root("Ignored".to_string())),
            ),
        ],
    };

    assert_eq!(output_types(&effect), vec![kit_presence(), message]);
}

/// A Swift request effect with unit output awaits the handler without binding a
/// `Void` constant and serializes `()` directly.
#[test]
fn handler_swift_unit_output() {
    #[derive(Facet)]
    struct Delay;

    impl Operation for Delay {
        type Output = ();
        const KIND: Option<OperationKind> = Some(OperationKind::Request);
    }

    #[derive(Facet)]
    #[repr(C)]
    #[facet(rename = "Effect")]
    enum UnitEffect {
        Delay(Delay),
        Http(HttpRequest),
    }

    let mut registry = TypeRegistry::new();
    registry
        .register_type::<UnitEffect>()
        .expect("should register the effect")
        .register_type::<HttpResult>()
        .expect("should register the non-unit output");
    registry
        .register_root_effect::<UnitEffect>()
        .expect("should start recording the effect")
        .variant::<Delay>("Delay")
        .expect("Delay")
        .variant::<HttpRequest>("Http")
        .expect("Http")
        .finish();

    let generator = registry.build().expect("should build the registry");
    let effects = generator.effects().to_vec();
    let registry = generator.registry();
    let mut config = CodeGeneratorConfig::new("Shared".to_string());
    config.update_from(&registry);
    let registry = respell::<Swift>(&registry, &mut config);

    let (name, format) = registry
        .iter()
        .find(|(name, _)| name.name == "Effect")
        .expect("the registry should contain the effect");
    let container = Container::from((name, format));
    let ctx = EmitContext::top_level(&container, &config);

    let mut buffer = Vec::new();
    {
        let mut w = IndentedWriter::new(&mut buffer, IndentConfig::Space(4));
        let plugin = EffectHandlerPlugin::new(&effects.into(), None);
        EmitterPlugin::<Swift>::after_type(&plugin, &mut w, &ctx).expect("the plugin should write");
    }
    let source = String::from_utf8(buffer).expect("the plugin should write valid UTF-8");

    assert!(
        source.contains(
            "        case .delay(let operation):\n\
             \x20           Task {\n\
             \x20               await handler.delay(operation)\n\
             \x20               resolve(id, serializeEffectOutput { serializer in\n\
             \x20                   try serializer.serialize_unit(value: ())\n\
             \x20               })\n\
             \x20           }"
        ),
        "expected unit request arm without `let output =`:\n{source}"
    );
    assert!(
        source.contains(
            "        case .http(let operation):\n\
             \x20           Task {\n\
             \x20               let output = await handler.http(operation)\n\
             \x20               resolve(id, serializeEffectOutput { serializer in\n\
             \x20                   try output.serialize(serializer: serializer)\n\
             \x20               })\n\
             \x20           }"
        ),
        "expected non-unit request arm to keep binding `output`:\n{source}"
    );
}

// ---------------------------------------------------------------------------
// C# names
// ---------------------------------------------------------------------------

/// The record of a variant is the variant name in `UpperCamelCase`, with a
/// trailing underscore when that is the name of the enum.
#[test]
fn csharp_variant_record_follows_the_emitter() {
    assert_eq!(super::csharp_variant_record("Effect", "Render"), "Render");
    assert_eq!(super::csharp_variant_record("Effect", "Effect"), "Effect_");
    assert_eq!(
        super::csharp_variant_record("my_effect", "MyEffect"),
        "MyEffect_"
    );
    assert_eq!(
        super::csharp_variant_record("Effect", "get_value"),
        "GetValue"
    );
}

/// An effect with a variant named like the effect, and a variant named
/// `Value`. In C#, the record of the first is `Effect.Effect_`, and the
/// property of the record `Effect.Value` is `Value_`.
fn variant_named_like_its_effect() -> (Registry, Vec<EffectMeta>) {
    #[derive(Facet)]
    #[repr(C)]
    #[facet(rename = "Effect")]
    enum ClashFfi {
        Render(RenderOperation),
        Effect(HttpRequest),
        Value(Subscribe),
    }

    let mut registry = TypeRegistry::new();
    registry
        .register_type::<ClashFfi>()
        .expect("should register the effect")
        .register_type::<Request<ClashFfi>>()
        .expect("should register the request")
        .register_type::<HttpResult>()
        .expect("should register the request output")
        .register_type::<Message>()
        .expect("should register the stream output")
        .register_type::<Event>()
        .expect("should register the event")
        .register_type::<ViewModel>()
        .expect("should register the view model");
    registry
        .register_root_effect::<ClashFfi>()
        .expect("should start recording the effect")
        .variant::<RenderOperation>("Render")
        .expect("Render")
        .variant::<HttpRequest>("Effect")
        .expect("Effect")
        .variant::<Subscribe>("Value")
        .expect("Value")
        .finish();

    let generator = registry.build().expect("should build the registry");
    let effects = generator.effects().to_vec();

    (generator.registry(), effects)
}

/// Each C# plugin refers to the record of a variant by the name that the
/// emitter gives it.
#[test]
fn csharp_refers_to_a_variant_named_like_its_effect_by_its_record() {
    let source = emit_from::<CSharp>(
        variant_named_like_its_effect(),
        &|w, ctx, effects, app, site| {
            let effects: std::sync::Arc<[EffectMeta]> = effects.to_vec().into();
            let operation_kind = OperationKindPlugin::new(&effects);
            let handler = EffectHandlerPlugin::new(&effects, Some(site.clone()));
            let core = CorePlugin::new(&effects, site.clone(), app.clone(), None);
            EmitterPlugin::<CSharp>::type_body(&operation_kind, w, ctx)?;
            EmitterPlugin::<CSharp>::after_type(&handler, w, ctx)?;
            EmitterPlugin::<CSharp>::after_type(&core, w, ctx)
        },
    );

    for expected in [
        "Shared.Effect.Effect_ => Shared.OperationKind.Request,",
        // `Dispatch` has a parameter `effect`, so the binding is `effect_`.
        "case Shared.Effect.Effect_ effect_:",
        "_ = DispatchEffect(effect_.Value, id);",
        "case Shared.Effect.Value value:",
        "_handler.Value(value.Value_, new DelegateEffectSink<Message>(item =>",
        "if (request.Effect is Shared.Effect.Render)",
    ] {
        assert!(
            source.contains(expected),
            "expected `{expected}` in the generated C#:\n{source}"
        );
    }
    assert!(
        !source.contains("Shared.Effect.Effect "),
        "expected no reference to a record `Effect.Effect`:\n{source}"
    );
}

/// An effect with a name that is not in `UpperCamelCase`. In C#, its record
/// is `MyEffect`.
fn effect_named_in_snake_case() -> (Registry, Vec<EffectMeta>) {
    #[derive(Facet)]
    #[repr(C)]
    #[facet(rename = "my_effect")]
    enum SnakeFfi {
        Render(RenderOperation),
        Http(HttpRequest),
    }

    let mut registry = TypeRegistry::new();
    registry
        .register_type::<SnakeFfi>()
        .expect("should register the effect")
        .register_type::<Request<SnakeFfi>>()
        .expect("should register the request")
        .register_type::<HttpResult>()
        .expect("should register the request output")
        .register_type::<Event>()
        .expect("should register the event")
        .register_type::<ViewModel>()
        .expect("should register the view model");
    registry
        .register_root_effect::<SnakeFfi>()
        .expect("should start recording the effect")
        .variant::<RenderOperation>("Render")
        .expect("Render")
        .variant::<HttpRequest>("Http")
        .expect("Http")
        .finish();

    let generator = registry.build().expect("should build the registry");
    let effects = generator.effects().to_vec();

    (generator.registry(), effects)
}

/// Each C# plugin refers to the record of the effect by the name that the
/// emitter gives it.
#[test]
fn csharp_refers_to_an_effect_by_its_record() {
    let source = emit_from::<CSharp>(
        effect_named_in_snake_case(),
        &|w, ctx, effects, app, site| {
            let effects: std::sync::Arc<[EffectMeta]> = effects.to_vec().into();
            let operation_kind = OperationKindPlugin::new(&effects);
            let handler = EffectHandlerPlugin::new(&effects, Some(site.clone()));
            let core = CorePlugin::new(&effects, site.clone(), app.clone(), None);
            EmitterPlugin::<CSharp>::type_body(&operation_kind, w, ctx)?;
            EmitterPlugin::<CSharp>::after_type(&handler, w, ctx)?;
            EmitterPlugin::<CSharp>::after_type(&core, w, ctx)
        },
    );

    for expected in [
        "Shared.MyEffect.Http => Shared.OperationKind.Request,",
        "case Shared.MyEffect.Http http:",
        "if (request.Effect is Shared.MyEffect.Render)",
    ] {
        assert!(
            source.contains(expected),
            "expected `{expected}` in the generated C#:\n{source}"
        );
    }
    assert!(
        !source.contains("my_effect"),
        "expected no reference to `my_effect`:\n{source}"
    );
}

/// A C# namespace is the module name with each segment in `UpperCamelCase`.
#[test]
fn csharp_namespace_follows_the_emitter() {
    let namespace =
        |module: &str| super::csharp_namespace(&CodeGeneratorConfig::new(module.to_string()));

    assert_eq!(namespace("Shared"), "Shared");
    assert_eq!(namespace("example.shared"), "Example.Shared");
    assert_eq!(namespace("shared_types"), "SharedTypes");
}

// ---------------------------------------------------------------------------
// TypeScript import of the bincode runtime
// ---------------------------------------------------------------------------

/// A config with an external package for the `bincode` namespace.
fn bincode_package(location: PackageLocation, module_name: Option<&str>) -> CodeGeneratorConfig {
    CodeGeneratorConfig::new("Shared".to_string()).with_external_package(
        "bincode",
        ExternalPackage {
            for_namespace: "bincode".to_string(),
            location,
            module_name: module_name.map(ToString::to_string),
            version: None,
        },
    )
}

/// The import path of the bincode runtime is the import path that
/// facet-generate gives an external package.
#[test]
fn bincode_import_path_follows_the_typescript_installer() {
    let path = |location: PackageLocation, module_name: Option<&str>| {
        super::bincode_import_path(&bincode_package(location, module_name))
    };
    let url = |url: &str| PackageLocation::Url(url.to_string());

    assert_eq!(
        super::bincode_import_path(&CodeGeneratorConfig::new("Shared".to_string())),
        "./bincode"
    );
    assert_eq!(
        path(PackageLocation::Path("../bincode".to_string()), None),
        "bincode"
    );
    assert_eq!(
        path(
            PackageLocation::Path("../bincode".to_string()),
            Some("runtime")
        ),
        "bincode/runtime"
    );
    assert_eq!(
        path(url("https://example.com/js-bincode"), None),
        "js-bincode"
    );
    assert_eq!(
        path(url("https://example.com/@example/bincode"), None),
        "@example/bincode"
    );
    assert_eq!(
        path(url("https://example.com/js-bincode/"), None),
        "js-bincode"
    );
    assert_eq!(
        path(url("https://example.com/js-bincode.git"), None),
        "js-bincode"
    );
    assert_eq!(
        path(
            url("https://example.com/@example/bincode.git/?ref=main#readme"),
            None
        ),
        "@example/bincode"
    );
    // C# reads the `module_name` of a `Url` package as the NuGet package ID,
    // so TypeScript does not use it.
    assert_eq!(
        path(
            url("https://example.com/js-bincode"),
            Some("Example.Bincode")
        ),
        "js-bincode"
    );
}

/// The generated TypeScript imports a `Url` package by the name of its
/// `package.json` dependency.
#[test]
fn typescript_imports_a_url_package_by_its_dependency_name() {
    let (registry, effects) = fixture();
    let mut config = bincode_package(
        PackageLocation::Url("https://example.com/@example/bincode.git".to_string()),
        None,
    );
    config.update_from(&registry);
    let app = app_meta(&registry);

    let plugin = CorePlugin::new(
        &effects.clone().into(),
        site_of(&registry, &effects),
        app,
        None,
    );
    assert_eq!(
        EmitterPlugin::<TypeScript>::imports(&plugin, &config),
        vec![r#"import { BincodeDeserializer } from "@example/bincode";"#.to_string()]
    );
}

/// The copy of the upstream rule in `bincode_import_path` gives the path that
/// facet-generate's own `BincodePlugin` gives the `serde` runtime, for the
/// same package.
#[test]
fn bincode_import_path_agrees_with_the_bincode_plugin() {
    use facet_generate::generation::bincode::BincodePlugin;

    for (location, module_name) in [
        (PackageLocation::Path("../runtime".to_string()), None),
        (PackageLocation::Path("../runtime".to_string()), Some("lib")),
        (
            PackageLocation::Url("https://example.com/js-runtime".to_string()),
            None,
        ),
        (
            PackageLocation::Url(
                "https://example.com/@example/runtime.git/?ref=main#readme".to_string(),
            ),
            Some("Example.Runtime"),
        ),
    ] {
        let package = |namespace: &str| ExternalPackage {
            for_namespace: namespace.to_string(),
            location: location.clone(),
            module_name: module_name.map(ToString::to_string),
            version: None,
        };
        let config = CodeGeneratorConfig::new("Shared".to_string())
            .with_external_package("bincode", package("bincode"))
            .with_external_package("serde", package("serde"));

        // The two packages differ only in `for_namespace`, which a `Path`
        // package uses as its name.
        let expected = EmitterPlugin::<TypeScript>::imports(&BincodePlugin, &config)
            .concat()
            .replace("serde", "bincode");
        let actual = format!(
            r#"import type {{ Serializer, Deserializer }} from "{}";"#,
            super::bincode_import_path(&config)
        );
        assert_eq!(actual, expected, "for {location:?} and {module_name:?}");
    }
}
