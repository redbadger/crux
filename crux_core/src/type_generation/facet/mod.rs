//! Generation of foreign language types (currently Swift, Kotlin, C#, TypeScript) for Crux
//!
//! Type generation runs from your core crate itself — the one usually called
//! `shared` — which carries a small binary to drive it. There is no separate
//! crate for it: the examples put the binary in `shared/src/bin/codegen.rs`
//! and gate it on a feature, so an ordinary build of the core never compiles
//! it.
//!
//! ```toml
//! [[bin]]
//! name = "codegen"
//! required-features = ["codegen"]
//!
//! [features]
//! facet_typegen = ["crux_core/facet_typegen"]
//! codegen = ["facet_typegen", "dep:anyhow", "dep:clap"]
//! ```
//!
//! This module is behind the `facet_typegen` feature, so it is never compiled
//! into the core you ship.
//!
//! The binary takes the language and the output directory from its arguments
//! and generates into them; stripped of that plumbing, it does this:
//!
//! ```rust
//! # mod shared {
//! #     use crux_core::Command;
//! #     use crux_core::render::RenderOperation;
//! #     use crux_core::macros::effect;
//! #     use facet::Facet;
//! #     #[derive(Default)]
//! #     pub struct App;
//! #     #[derive(Facet)]
//! #     #[repr(C)]
//! #     pub enum Event {
//! #         None,
//! #     }
//! #     #[effect(facet_typegen)]
//! #     pub enum Effect {
//! #         Render(RenderOperation),
//! #     }
//! #     #[derive(Facet)]
//! #     pub struct ViewModel;
//! #     impl crux_core::App for App {
//! #         type Event = Event;
//! #         type Model = ();
//! #         type ViewModel = ViewModel;
//! #         type Effect = Effect;
//! #         fn update(&self, _event: Event, _model: &mut Self::Model) -> Command<Effect, Event> {
//! #             todo!()
//! #         }
//! #         fn view(&self, _model: &Self::Model) -> Self::ViewModel {
//! #             todo!();
//! #         }
//! #     }
//! # }
//! use crux_core::type_generation::facet::{Config, TypeRegistry};
//! use tempfile::tempdir;
//! use shared::App;
//!
//! # fn main() -> Result<(), crux_core::type_generation::facet::TypeGenError> {
//! let tmp_dir = tempdir()?;
//! let output_root = tmp_dir.path();
//!
//! let typegen = TypeRegistry::new().register_app::<App>()?.build()?;
//!
//! typegen.swift(
//!     &Config::builder("App", &output_root.join("swift"))
//!     .build()
//! )?;
//!
//! typegen.kotlin(
//!     &Config::builder("com.crux.examples.counter", output_root.join("kotlin"))
//!     .build()
//! )?;
//!
//! typegen.csharp(
//!     &Config::builder("CounterApp.Shared", output_root.join("csharp"))
//!     .build()
//! )?;
//!
//! typegen.typescript(
//!     &Config::builder("app", output_root.join("typescript"))
//!     .build()
//! )?;
//! # Ok(())
//! # }
//! ```
//!
//! ## Bridging to the FFI bindings
//!
//! The generated `Core` talks to the core through a `CoreBridge`, which a
//! shell normally implements over its FFI bindings. Name the `BoltFFI` bindings
//! with [`CodeGenerator::boltffi`] and that adapter is generated too, as an
//! `FfiBridge`, along with a one-argument `Core` constructor that uses it:
//!
//! ```rust
//! # use crux_core::type_generation::facet::{BoltFfi, PackageLocation, TypeRegistry};
//! let typegen = TypeRegistry::new().build()?.boltffi(
//!     BoltFfi::new()
//!         .swift("Shared")
//!         .kotlin()
//!         .typescript("shared", PackageLocation::Path("../pkg".into()))
//!         .csharp(),
//! );
//! # let _ = typegen;
//! # Ok::<(), crux_core::type_generation::facet::TypeGenError>(())
//! ```
//!
//! The shell then writes `Core(handler: MyHandler())` in Swift,
//! `Core(handler, scope)` in Kotlin, `await Core.create(handler, onView)` in
//! TypeScript and `new Core(handler)` in C#. A language you do not name is
//! generated exactly as before.
mod app;
mod boltffi;
mod effects;
mod plugins;

use std::{
    fs::{self, File},
    io::Write,
    path::Path,
    process::Command,
    result::Result,
    sync::Arc,
};

use facet::Facet;
pub use facet_generate::generation::{Config, ExternalPackage, PackageLocation};
/// The shape of a type in the registry, as reflected by facet-generate. Part
/// of [`EffectVariantMeta`].
pub use facet_generate::reflection::format::{Format, QualifiedTypeName};
use facet_generate::{
    Registry,
    generation::{bincode::BincodePlugin, csharp, kotlin, swift, typescript},
    reflection::{RegistryBuilder, format::Namespace},
};
use log::info;
use serde_json::json;
use thiserror::Error;

pub use self::app::AppMeta;
pub use self::boltffi::{BoltFfi, CSharpFfi, KotlinFfi, SwiftFfi, TypeScriptFfi};
pub use self::effects::{EffectBuilder, EffectMeta, EffectVariantMeta};
use self::plugins::{CorePlugin, EffectHandlerPlugin, FFI_BRIDGE_FILE, OperationKindPlugin};
use crate::App;

#[derive(Error, Debug)]
pub enum TypeGenError {
    #[error("type generation failed: {0}")]
    Generation(String),
    #[error("error writing generated types")]
    Io(#[from] std::io::Error),
    #[error(
        "`pnpm` is needed for TypeScript type generation, but it could not be found in PATH.\nPlease install it from https://pnpm.io/installation"
    )]
    PnpmNotFound(#[source] std::io::Error),
    /// A command run on the generated package, such as `tsc`, exited
    /// unsuccessfully. Its output is inherited, so its diagnostics are printed
    /// above the error.
    #[error("`{command}` failed ({status}) on the generated package; see its output above")]
    CommandFailed {
        command: String,
        status: std::process::ExitStatus,
    },
}

impl From<facet_generate::generation::GenerationError> for TypeGenError {
    fn from(e: facet_generate::generation::GenerationError) -> Self {
        Self::Generation(e.to_string())
    }
}

pub trait Export {
    /// Register types with the type registry.
    /// # Errors
    /// Returns a [`TypeGenError`] if the type generation fails.
    fn register_types(registry: &mut TypeRegistry) -> Result<&mut TypeRegistry, TypeGenError>;
}

impl Export for () {
    fn register_types(registry: &mut TypeRegistry) -> Result<&mut TypeRegistry, TypeGenError> {
        Ok(registry)
    }
}

/// Names the generated shell API claims in the primary effect's namespace.
/// A registered type in that namespace using one of these would be silently
/// shadowed, so [`TypeRegistry::build`] rejects it instead.
const RESERVED_TYPE_NAMES: &[&str] = &[
    "OperationKind",
    "EffectHandler",
    "IEffectHandler",
    "EffectSink",
    "IEffectSink",
    "EffectDispatcher",
    "Core",
    "CoreBridge",
    "ICoreBridge",
    // Only emitted when `boltffi` is configured, but reserved unconditionally:
    // whether a shared type clashes should not depend on how the shell is
    // wired up. The type is named like the file it is written into.
    FFI_BRIDGE_FILE,
];

/// The range of the `typescript` dev dependency in the `package.json` that
/// [`CodeGenerator::typescript`] writes, unless the app sets a different range
/// with [`CodeGenerator::typescript_version`].
pub const DEFAULT_TYPESCRIPT_VERSION: &str = "^7.0.2";

/// Names that the generated shell API claims only when a variant of the
/// effect is in a handler group: the Swift protocol and the C# interface that
/// forward the methods of each group. An app without groups can still use
/// them.
///
/// The TypeScript function `groupedEffectHandler` is a value, not a type. Its
/// name is in lower camel case, and the names of Rust types are in upper camel
/// case, so it needs no check.
const GROUPED_TYPE_NAMES: &[&str] = &["GroupedEffectHandler", "IGroupedEffectHandler"];

pub struct TypeRegistry {
    builder: RegistryBuilder,
    effects: Vec<EffectMeta>,
    app: Option<AppMeta>,
    /// The namespace in which [`register_type`](TypeRegistry::register_type) adds a type, if
    /// it is not ROOT. See [`TypeRegistry::register_in_namespace_of`].
    namespace: Option<Namespace>,
}

pub struct CodeGenerator {
    registry: Registry,
    effects: Arc<[EffectMeta]>,
    app: Option<AppMeta>,
    handlers: bool,
    core: bool,
    boltffi: Option<BoltFfi>,
    typescript_version: String,
}

/// The `TypeRegistry` struct stores the registered types so that they can be generated for foreign languages
/// use `TypeRegistry::new()` to create an instance
impl TypeRegistry {
    /// Creates an instance of the `TypeRegistry` struct for registration only
    #[must_use]
    pub fn new() -> Self {
        Self {
            builder: RegistryBuilder::new(),
            effects: Vec::new(),
            app: None,
            namespace: None,
        }
    }

    /// Register all the types used in app `A` to be shared with the Shell.
    ///
    /// Do this before calling [`CodeGenerator::swift`] or [`CodeGenerator::typescript`].
    /// This method would normally be called in a build.rs file of a sister crate responsible for
    /// creating "foreign language" type definitions for the FFI boundary.
    /// See the section on
    /// [creating the shared types crate](https://redbadger.github.io/crux/getting_started/core.html#create-the-shared-types-crate)
    /// in the Crux book for more information.
    /// The `Event` and `ViewModel` of the first app registered are also
    /// recorded as an [`AppMeta`], which is what the generated `Core` names in
    /// its signatures.
    ///
    /// # Errors
    /// Returns a [`TypeGenError`] if the type registration fails.
    pub fn register_app<'a, A: App>(&mut self) -> Result<&mut Self, TypeGenError>
    where
        A::Effect: Export,
        A::Event: Facet<'a>,
        A::ViewModel: Facet<'a> + 'static,
    {
        A::Effect::register_types(self).map_err(|e| TypeGenError::Generation(e.to_string()))?;

        self.register_type::<A::Event>()
            .map_err(|e| TypeGenError::Generation(e.to_string()))?
            .register_type::<A::ViewModel>()
            .map_err(|e| TypeGenError::Generation(e.to_string()))?;

        // The generated `Core` uses fixed names, so — like the handler API,
        // which is emitted for the first registered effect — the first app
        // registered is the one it is generated for.
        if self.app.is_none() {
            let event = self.named_type::<A::Event>("event")?;
            let view_model = self.named_type::<A::ViewModel>("view model")?;
            self.app = Some(AppMeta { event, view_model });
        }

        Ok(self)
    }

    /// The registry name of `T`, for the metadata the plugins read.
    fn named_type<'a, T: Facet<'a>>(&self, what: &str) -> Result<QualifiedTypeName, TypeGenError> {
        let format = self.builder.format_of::<T>().map_err(|e| {
            TypeGenError::Generation(format!(
                "couldn't reflect {what} {}: {e}",
                std::any::type_name::<T>()
            ))
        })?;

        let Format::TypeName(name) = format else {
            return Err(TypeGenError::Generation(format!(
                "{what} {} is not a named type",
                std::any::type_name::<T>()
            )));
        };

        Ok(name)
    }

    /// For each of the types that you want to share with the Shell, call this method:
    /// e.g.
    /// ```rust
    /// # use crux_core::type_generation::facet::{TypeGenError, TypeRegistry};
    /// #[derive(facet::Facet)]
    /// struct MyStruct;
    ///
    /// #[derive(facet::Facet)]
    /// #[repr(C)]
    /// enum MyEnum { None }
    ///
    /// fn register() -> Result<(), TypeGenError> {
    ///   TypeRegistry::new()
    ///     .register_type::<MyEnum>()?
    ///     .register_type::<MyStruct>()?
    ///     .build()?;
    ///   Ok(())
    /// }
    /// ```
    /// # Errors
    /// Returns a [`TypeGenError`] if the type registration fails.
    pub fn register_type<'a, 'de, T>(&mut self) -> Result<&mut Self, TypeGenError>
    where
        T: Facet<'a>,
    {
        let builder = std::mem::take(&mut self.builder);
        let added = match &self.namespace {
            Some(namespace) => builder.add_type_in::<T>(namespace.clone()),
            None => builder.add_type::<T>(),
        };
        self.builder = added.map_err(|e| {
            TypeGenError::Generation(format!(
                "couldn't register type {}: {e} {}",
                std::any::type_name::<T>(),
                T::SHAPE.type_identifier
            ))
        })?;

        Ok(self)
    }

    /// Calls `register`, and puts each type that it registers in the namespace of the effect
    /// enum `E`.
    ///
    /// `#[effect(facet_typegen)]` calls this method to register each operation and its output.
    /// You do not need to call it yourself. Each type has one namespace in the registry. `E`
    /// refers to its operations from its own namespace, so the operations and their outputs
    /// must be in that namespace too. A type with its own `#[facet(fg::namespace)]` keeps it.
    ///
    /// # Errors
    /// Returns a [`TypeGenError`] if `E` is not a named type, or if `register` fails.
    pub fn register_in_namespace_of<'a, E: Facet<'a>>(
        &mut self,
        register: impl for<'r> FnOnce(&'r mut Self) -> Result<&'r mut Self, TypeGenError>,
    ) -> Result<&mut Self, TypeGenError> {
        let format = self.builder.format_of::<E>().map_err(|e| {
            TypeGenError::Generation(format!(
                "couldn't reflect effect {}: {e}",
                std::any::type_name::<E>()
            ))
        })?;
        let Format::TypeName(name) = format else {
            return Err(TypeGenError::Generation(format!(
                "effect {} is not a named type",
                std::any::type_name::<E>()
            )));
        };
        let outer = self.namespace.replace(name.namespace);
        let result = register(self).map(|_| ());
        self.namespace = outer;
        result.map(|()| self)
    }

    /// Starts recording what type generation needs to know about the effect
    /// enum `E`: the [`OperationKind`](crate::OperationKind) each variant declares
    /// and the type its request resolves with.
    ///
    /// Called by `#[effect(facet_typegen)]`; you should not need to call it
    /// yourself. Register `E` with [`register_type`](Self::register_type)
    /// first, so that any `#[facet(rename)]` on it is already known.
    ///
    /// ```rust,ignore
    /// generator
    ///     .register_effect::<EffectFfi>()?
    ///     .variant::<RenderOperation>("Render")?
    ///     .variant::<HttpRequest>("Http")?
    ///     .finish();
    /// ```
    ///
    /// # Errors
    /// Returns a [`TypeGenError`] if `E` is not a named type.
    pub fn register_effect<'a, E: Facet<'a>>(&mut self) -> Result<EffectBuilder<'_>, TypeGenError> {
        let format = self.builder.format_of::<E>().map_err(|e| {
            TypeGenError::Generation(format!(
                "couldn't reflect effect {}: {e}",
                std::any::type_name::<E>()
            ))
        })?;

        let Format::TypeName(name) = format else {
            return Err(TypeGenError::Generation(format!(
                "effect {} is not a named type",
                std::any::type_name::<E>()
            )));
        };

        Ok(EffectBuilder::new(self, name))
    }

    /// Builds the type registry and returns a [`CodeGenerator`] instance.
    /// # Errors
    /// Returns a [`TypeGenError`] if the type registration fails, or if a
    /// registered type or effect variant claims a name that is already taken.
    pub fn build(&mut self) -> Result<CodeGenerator, TypeGenError> {
        let builder = std::mem::take(&mut self.builder);
        let effects: Arc<[EffectMeta]> = std::mem::take(&mut self.effects).into();
        let registry = builder
            .build()
            .map_err(|e| TypeGenError::Generation(e.to_string()))?;

        if !effects.is_empty() {
            validate_names(&registry, &effects)?;
        }

        Ok(CodeGenerator {
            registry,
            effects,
            app: self.app.clone(),
            handlers: true,
            core: true,
            typescript_version: DEFAULT_TYPESCRIPT_VERSION.to_string(),
            boltffi: None,
        })
    }
}

/// Rejects registered types and effect variants that would collide with the
/// generated effect handler API.
fn validate_names(registry: &Registry, effects: &[EffectMeta]) -> Result<(), TypeGenError> {
    let Some(primary) = effects.first() else {
        return Ok(());
    };

    for name in registry.keys() {
        if name.namespace == primary.effect.namespace
            && RESERVED_TYPE_NAMES.contains(&name.name.as_str())
        {
            return Err(TypeGenError::Generation(format!(
                "`{}` is generated for the shell API, so a shared type cannot be called that. Rename the type with `#[facet(rename = \"...\")]`.",
                name.name
            )));
        }
    }

    validate_groups(registry, effects)?;

    for effect in effects {
        let registry_variants = match registry.get(&effect.effect) {
            Some(facet_generate::reflection::format::ContainerFormat::Enum(variants, _, _)) => {
                Some(variants)
            }
            _ => None,
        };
        for variant in &effect.variants {
            // The name in the registry is the one after `#[facet(rename)]`.
            // Each language respells it, so the name that collides can differ
            // from the Rust identifier.
            let registry_name = registry_variants
                .and_then(|variants| variants.get(&u32::try_from(variant.index).ok()?))
                .map_or(variant.ident.as_str(), |named| named.name.as_str());

            if let Some(collision) =
                operation_kind_collision(&effect.effect.name, variant.ident.as_str(), registry_name)
            {
                return Err(TypeGenError::Generation(format!(
                    "variant `{}` of effect `{}` collides with the generated {collision}. Rename the variant with `#[facet(rename = \"...\")]`.",
                    variant.ident, effect.effect.name
                )));
            }
        }
    }

    Ok(())
}

/// Describes the generated `OperationKind` name that a variant of the effect
/// enum `effect` would take, or returns `None` if the variant does not take
/// one.
///
/// `ident` is the Rust identifier of the variant, and `registry_name` is its
/// name in the registry (after any `#[facet(rename)]`). The check compares the
/// name that each language emits: the C# emitter and the Swift emitter respell
/// the registry name, but Kotlin and TypeScript use it as it is.
fn operation_kind_collision(effect: &str, ident: &str, registry_name: &str) -> Option<String> {
    const KIND: &str = "OperationKind";

    if ident == KIND || registry_name == KIND {
        return Some(format!(
            "`{KIND}` type, because the variant is called `{KIND}`"
        ));
    }

    let record = csharp::variant_record_name(effect, registry_name);
    if record == KIND {
        return Some(format!(
            "`{KIND}` type, because the C# record of the variant is called `{record}`"
        ));
    }

    let case = swift::case_name(registry_name);
    if case == "operationKind" {
        return Some(format!(
            "`operationKind` accessor, because the Swift case of the variant is called `{case}`"
        ));
    }

    None
}

/// Removes the file or folder at `path`. A path that does not exist is not an
/// error.
fn remove_if_present(path: &Path) -> Result<(), TypeGenError> {
    let result = if path.is_dir() {
        fs::remove_dir_all(path)
    } else {
        fs::remove_file(path)
    };
    match result {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(TypeGenError::Io(e)),
        _ => Ok(()),
    }
}

/// One target in the `exports` map of the generated TypeScript package.
#[derive(serde::Serialize)]
#[serde(untagged)]
enum ExportTarget {
    /// A file that the package exports as it is, such as `package.json`.
    File(String),
    /// A module, with its declarations and its JavaScript.
    ///
    /// The field order is important. Node.js and TypeScript use the first
    /// condition that matches, so `types` must come before `default`.
    Module { types: String, default: String },
}

impl ExportTarget {
    fn module(path: &str) -> Self {
        Self::Module {
            types: format!("./{path}.d.ts"),
            default: format!("./{path}.js"),
        }
    }
}

/// The `package.json` of the generated TypeScript package.
#[derive(serde::Serialize)]
struct TypeScriptManifest {
    /// The fields that the facet-generate installer wrote.
    #[serde(flatten)]
    fields: serde_json::Map<String, serde_json::Value>,
    main: String,
    types: String,
    exports: std::collections::BTreeMap<&'static str, ExportTarget>,
}

/// Adds `main`, `types` and `exports` to the `package.json` in `output_dir`,
/// and keeps the fields that the facet-generate installer wrote.
///
/// `tsc` emits modules in the `commonjs` format of `tsconfig.json`. Without
/// an `exports` map, the ES module resolver of Node.js cannot resolve a
/// subpath such as `shared_types/app`.
fn add_typescript_exports(output_dir: &Path, package_name: &str) -> Result<(), TypeGenError> {
    let path = output_dir.join("package.json");
    let manifest = fs::read_to_string(&path)?;
    let mut fields: serde_json::Map<String, serde_json::Value> =
        serde_json::from_str(&manifest).map_err(|e| TypeGenError::Generation(e.to_string()))?;
    for key in ["main", "types", "exports"] {
        fields.remove(key);
    }

    let manifest = TypeScriptManifest {
        fields,
        main: format!("./{package_name}.js"),
        types: format!("./{package_name}.d.ts"),
        exports: [
            (".", ExportTarget::module(package_name)),
            ("./*", ExportTarget::module("*")),
            ("./bincode", ExportTarget::module("bincode/index")),
            ("./serde", ExportTarget::module("serde/index")),
            // Without this entry, `./*` maps `package.json` to
            // `./package.json.js`, and tools cannot read the manifest.
            (
                "./package.json",
                ExportTarget::File("./package.json".to_string()),
            ),
        ]
        .into_iter()
        .collect(),
    };
    let manifest = serde_json::to_string_pretty(&manifest)
        .map_err(|e| TypeGenError::Generation(e.to_string()))?;
    fs::write(&path, manifest)?;
    Ok(())
}

/// Runs `pnpm` with `args` in `dir`, failing unless it exits successfully.
///
/// Output is inherited rather than captured, so `tsc`'s diagnostics reach the
/// user.
fn run_pnpm(dir: &Path, args: &[&str]) -> Result<(), TypeGenError> {
    let status = Command::new("pnpm")
        .current_dir(dir)
        .args(args)
        .status()
        .map_err(|e| match e.kind() {
            std::io::ErrorKind::NotFound => TypeGenError::PnpmNotFound(e),
            _ => TypeGenError::Io(e),
        })?;
    if status.success() {
        Ok(())
    } else {
        Err(TypeGenError::CommandFailed {
            command: format!("pnpm {}", args.join(" ")),
            status,
        })
    }
}

/// Rejects handler groups that the generated handler API cannot express.
///
/// A group name must be in upper camel case. The render variant cannot be in
/// a group, because `EffectHandler` declares `render` itself. The generated
/// `<Group>Handler` (and `I<Group>Handler` in C#) must not be a name that the
/// shell API uses or the name of a registered type. A group cannot have the
/// name of a variant in no group, because in C# its property would have the
/// name of the method of that variant. Two variants with the same group name
/// are in the same group, not in two groups.
///
/// The plugins write the group handlers and `GroupedEffectHandler` next to
/// the effect enum, so the check compares with the registered types in the
/// namespace of the effect enum only.
fn validate_groups(registry: &Registry, effects: &[EffectMeta]) -> Result<(), TypeGenError> {
    use facet_generate::reflection::format::{ContainerFormat, Namespace};
    use heck::ToUpperCamelCase;

    let upper_camel = |name: &str| {
        name.chars().next().is_some_and(|c| c.is_ascii_uppercase())
            && name.chars().all(|c| c.is_ascii_alphanumeric())
            && name == name.to_upper_camel_case()
    };
    let registered = |namespace: &Namespace, name: &str| {
        registry
            .keys()
            .any(|key| &key.namespace == namespace && key.name == name)
    };

    // The handler plugins name a method after the variant in the registry,
    // which has a rename applied. Without the effect in the registry, the
    // name is the Rust identifier.
    let emitted_name = |effect: &QualifiedTypeName, variant: &EffectVariantMeta| {
        let named = match registry.get(effect) {
            Some(ContainerFormat::Enum(variants, ..)) => u32::try_from(variant.index)
                .ok()
                .and_then(|index| variants.get(&index)),
            _ => None,
        };
        named.map_or_else(|| variant.ident.clone(), |named| named.name.clone())
    };

    for effect in effects {
        let effect_name = &effect.effect.name;
        let namespace = &effect.effect.namespace;
        let mut seen: Vec<&str> = Vec::new();
        for variant in &effect.variants {
            let Some(group) = variant.group.as_deref() else {
                continue;
            };
            if variant.render {
                return Err(TypeGenError::Generation(format!(
                    "variant `{}` of effect `{effect_name}` carries the render operation, so it cannot be in a group. The generated `Core` handles it. Remove its `#[codegen(group = ...)]`.",
                    variant.ident
                )));
            }
            if seen.contains(&group) {
                continue;
            }
            seen.push(group);

            if !upper_camel(group) {
                // The same suggestion as `#[codegen(group = ...)]` gives.
                let suggestion = Some(group.to_upper_camel_case())
                    .filter(|suggestion| upper_camel(suggestion))
                    .map_or_else(
                        || "a name such as `Store`".to_string(),
                        |suggestion| format!("`{suggestion}`"),
                    );
                return Err(TypeGenError::Generation(format!(
                    "effect group `{group}` is not in upper camel case. A group name becomes part of a type name in the shell (`<Name>Handler`), so use {suggestion}."
                )));
            }
            // In C#, `IGroupedEffectHandler` has a property with the name of
            // the group, and `IEffectHandler` has a method with the name of
            // each variant in no group. A class cannot have a property and a
            // method with the same name, so it would have to implement one
            // of them explicitly. A variant in the group itself is not a
            // problem, because `IGroupedEffectHandler` implements its method.
            // In Swift, Kotlin and TypeScript, the names cannot clash.
            if let Some(variant) = effect
                .variants
                .iter()
                .filter(|variant| variant.group.is_none())
                .map(|variant| emitted_name(&effect.effect, variant))
                .find(|name| name == group)
            {
                return Err(TypeGenError::Generation(format!(
                    "effect group `{group}` has the same name as the variant `{variant}`, which is in no group. In C#, the property of the group and the method of the variant would have the same name. Choose a different group name."
                )));
            }
            for handler in [format!("{group}Handler"), format!("I{group}Handler")] {
                if RESERVED_TYPE_NAMES.contains(&handler.as_str())
                    || GROUPED_TYPE_NAMES.contains(&handler.as_str())
                {
                    return Err(TypeGenError::Generation(format!(
                        "effect group `{group}` would generate `{handler}`, which the shell API uses for something else. Choose a different group name."
                    )));
                }
                if registered(namespace, &handler) {
                    return Err(TypeGenError::Generation(format!(
                        "effect group `{group}` would generate `{handler}`, but a shared type has that name. Choose a different group name, or rename the type with `#[facet(rename = \"...\")]`."
                    )));
                }
            }
        }

        if !seen.is_empty()
            && let Some(name) = GROUPED_TYPE_NAMES
                .iter()
                .find(|name| registered(namespace, name))
        {
            return Err(TypeGenError::Generation(format!(
                "`{name}` is generated for the shell API when an effect has groups, so a shared type cannot be called that. Rename the type with `#[facet(rename = \"...\")]`."
            )));
        }
    }

    Ok(())
}

impl Default for TypeRegistry {
    fn default() -> Self {
        Self::new()
    }
}

impl CodeGenerator {
    /// Generates types for Swift
    /// e.g.
    /// ```rust
    /// # use crux_core::type_generation::facet::{Config, TypeRegistry};
    /// # use std::env::temp_dir;
    /// # let mut typegen = TypeRegistry::new().build()?;
    /// # let output_root = temp_dir().join("crux_core_typegen_doctest");
    /// typegen.swift(
    ///     &Config::builder("App", output_root.join("swift"))
    ///     .build()
    /// )?;
    /// # Ok::<(), crux_core::type_generation::facet::TypeGenError>(())
    /// ```
    ///
    /// # Errors
    /// Errors that can occur during type generation.
    pub fn swift(&self, config: &Config) -> Result<(), TypeGenError> {
        info!("Generating Swift types");
        self.check_boltffi()?;
        let path = config.out_dir.join(&config.package_name);

        fs::create_dir_all(&path)?;

        let mut installer = swift::Installer::new(&config.package_name, &path)
            .plugin(BincodePlugin)
            .plugin(OperationKindPlugin::new(&self.effects));
        if self.handlers {
            installer = installer.plugin(EffectHandlerPlugin::new(&self.effects));
            if let Some(core) = self.core_plugin() {
                installer = installer.plugin(core);
            }
        }
        installer
            .external_packages(&config.external_packages)
            .platforms(&config.platforms)
            .generate(&self.registry)?;

        Ok(())
    }

    /// Generates types for Kotlin
    /// e.g.
    /// ```rust
    /// # use crux_core::type_generation::facet::{Config, TypeRegistry};
    /// # use std::env::temp_dir;
    /// # let mut typegen = TypeRegistry::new().build()?;
    /// # let output_root = temp_dir().join("crux_core_typegen_doctest");
    /// typegen.kotlin(
    ///     &Config::builder("com.crux.example", output_root.join("kotlin"))
    ///     .build()
    /// )?;
    /// # Ok::<(), crux_core::type_generation::facet::TypeGenError>(())
    /// ```
    ///
    /// # Errors
    /// Errors that can occur during type generation.
    pub fn kotlin(&self, config: &Config) -> Result<(), TypeGenError> {
        info!("Generating Kotlin types");
        self.check_boltffi()?;
        fs::create_dir_all(&config.out_dir)?;

        let package_path = config.package_name.replace('.', "/");

        // remove any existing generated shared types, this ensures that we remove no longer used types
        fs::remove_dir_all(config.out_dir.join(&package_path)).unwrap_or(());

        // The shell compiles the generated sources in its own Gradle module,
        // so the installer does not write a `build.gradle.kts`. Kotlin 2.4
        // tries to compile a `.kts` file in a source directory as a script,
        // so this also removes the file that an earlier version wrote.
        remove_if_present(&config.out_dir.join("build.gradle.kts"))?;

        let mut installer = kotlin::Installer::new(&config.package_name, &config.out_dir)
            .package_manifest(false)
            .plugin(BincodePlugin)
            .plugin(OperationKindPlugin::new(&self.effects));
        if self.handlers {
            installer = installer.plugin(EffectHandlerPlugin::new(&self.effects));
            if let Some(core) = self.core_plugin() {
                installer = installer.plugin(core);
            }
        }
        installer
            .external_packages(&config.external_packages)
            .generate(&self.registry)?;

        Ok(())
    }

    /// Generates types for C#
    /// e.g.
    /// ```rust
    /// # use crux_core::type_generation::facet::{Config, TypeRegistry};
    /// # use std::env::temp_dir;
    /// # let mut typegen = TypeRegistry::new().build()?;
    /// # let output_root = temp_dir().join("crux_core_typegen_doctest");
    /// typegen.csharp(
    ///     &Config::builder("CounterApp.Shared", output_root.join("csharp"))
    ///     .build()
    /// )?;
    /// # Ok::<(), crux_core::type_generation::facet::TypeGenError>(())
    /// ```
    ///
    /// # Errors
    /// Errors that can occur during type generation.
    pub fn csharp(&self, config: &Config) -> Result<(), TypeGenError> {
        info!("Generating C# types");
        self.check_boltffi()?;
        fs::create_dir_all(&config.out_dir)?;

        let package_path = config.package_name.replace('.', "/");

        // remove any existing generated shared types, this ensures that we remove no longer used types
        fs::remove_dir_all(config.out_dir.join(&package_path)).unwrap_or(());

        let mut installer = csharp::Installer::new(&config.package_name, &config.out_dir)
            .plugin(BincodePlugin)
            .plugin(OperationKindPlugin::new(&self.effects));
        if self.handlers {
            installer = installer.plugin(EffectHandlerPlugin::new(&self.effects));
            if let Some(core) = self.core_plugin() {
                installer = installer.plugin(core);
            }
        }
        installer
            .external_packages(&config.external_packages)
            .generate(&self.registry)?;

        Ok(())
    }

    /// Generates types for TypeScript
    /// e.g.
    /// ```rust
    /// # use crux_core::type_generation::facet::{Config, TypeRegistry};
    /// # use std::env::temp_dir;
    /// # let mut typegen = TypeRegistry::new().build()?;
    /// # let output_root = temp_dir().join("crux_core_typegen_doctest");
    /// typegen.typescript(
    ///     &Config::builder("app", output_root.join("typescript"))
    ///     .build()
    /// )?;
    /// # Ok::<(), crux_core::type_generation::facet::TypeGenError>(())
    /// ```
    ///
    /// The output directory becomes an npm package. Its `package.json`
    /// has an `exports` map, so Node.js and bundlers can resolve
    /// `<package>` (the `<package_name>` module), `<package>/bincode`,
    /// `<package>/serde` and `<package>/<module>` for each other generated
    /// module.
    ///
    /// Before it generates, this function deletes the `node_modules`
    /// folder, `pnpm-lock.yaml` and `tsconfig.tsbuildinfo` in the output
    /// directory. Then a lockfile from an earlier build cannot stop
    /// `pnpm install` (for example a frozen install on CI), and
    /// `tsc --build` always emits the modules again.
    ///
    /// # Errors
    /// Errors that can occur during type generation, including
    /// [`TypeGenError::CommandFailed`] if `pnpm install` fails or `tsc`
    /// rejects the generated package.
    pub fn typescript(&self, config: &Config) -> Result<(), TypeGenError> {
        info!("Generating TypeScript types");
        self.check_boltffi()?;
        fs::create_dir_all(&config.out_dir)?;
        let output_dir = &config.out_dir;

        // Remove what `pnpm install` and `tsc --build` made in an earlier
        // build. A stale lockfile fails a frozen install, and a stale build
        // info file can make `tsc --build` skip the emit.
        remove_if_present(&output_dir.join("node_modules"))?;
        remove_if_present(&output_dir.join("pnpm-lock.yaml"))?;
        remove_if_present(&output_dir.join("tsconfig.tsbuildinfo"))?;

        let mut installer = typescript::Installer::new(&config.package_name, output_dir)
            .typescript_version(&self.typescript_version)
            .plugin(BincodePlugin)
            .plugin(OperationKindPlugin::new(&self.effects));
        if self.handlers {
            installer = installer.plugin(EffectHandlerPlugin::new(&self.effects));
            if let Some(core) = self.core_plugin() {
                installer = installer.plugin(core);
            }
        }
        installer
            .external_packages(&config.external_packages)
            .generate(&self.registry)?;

        add_typescript_exports(output_dir, &config.package_name)?;

        let ts_config_str = serde_json::to_string_pretty(&json!({
            "compilerOptions": {
                "target": "es2020",
                "module": "commonjs",
                "declaration": true,
                "esModuleInterop": true,
                "strict": true,
                "skipLibCheck": true,
                "forceConsistentCasingInFileNames": true
            }
        }))
        .map_err(|e| TypeGenError::Generation(e.to_string()))?;
        let mut output = File::create(output_dir.join("tsconfig.json"))?;
        write!(output, "{ts_config_str}")?;

        info!("Installing dependencies");
        run_pnpm(output_dir, &["install"])?;

        info!("Building TS code and emitting declarations");
        run_pnpm(output_dir, &["exec", "tsc", "--build"])?;

        Ok(())
    }

    /// Consumes the generator and returns the registry
    #[must_use]
    pub fn registry(self) -> Registry {
        self.registry
    }

    /// What was recorded about each registered effect enum, in registration
    /// order.
    #[must_use]
    pub fn effects(&self) -> &[EffectMeta] {
        &self.effects
    }

    /// The `Event` and `ViewModel` of the first registered app, or `None` if no
    /// app was registered.
    #[must_use]
    pub const fn app(&self) -> Option<&AppMeta> {
        self.app.as_ref()
    }

    /// Turns off emission of the effect handler API (`EffectSink`,
    /// `EffectHandler` and `EffectDispatcher`) and, because they are built
    /// on the dispatcher, the generated `CoreBridge` and `Core`.
    ///
    /// Use this if your shell dispatches effects by hand and the handler
    /// declarations are in the way. The `OperationKind` type and the
    /// per-effect accessor stay: a shell that resolves requests itself is
    /// exactly the shell that needs to know whether to resolve each one
    /// never, once, or many times, and the accessor is a plain method on the
    /// effect, as usable from a hand-written `switch` as from the dispatcher.
    #[must_use]
    pub const fn without_effect_handlers(mut self) -> Self {
        self.handlers = false;
        self
    }

    /// Turns off emission of `CoreBridge` and `Core`, keeping the effect
    /// handler API.
    ///
    /// Use this if your shell drives `EffectDispatcher` itself. To turn the
    /// handler API off as well, use
    /// [`without_effect_handlers`](Self::without_effect_handlers), which
    /// implies this.
    #[must_use]
    pub const fn without_core(mut self) -> Self {
        self.core = false;
        self
    }

    /// Names the `BoltFFI` bindings the generated `Core` should bridge to, so
    /// that an `FfiBridge` and a one-argument `Core` constructor are generated
    /// as well.
    ///
    /// Opt in per language — a language [`BoltFfi`] does not name is generated
    /// exactly as it is without this call.
    ///
    /// ```rust
    /// # use crux_core::type_generation::facet::{BoltFfi, TypeRegistry};
    /// let typegen = TypeRegistry::new()
    ///     .build()?
    ///     .boltffi(BoltFfi::new().swift("Shared").kotlin());
    /// # let _ = typegen;
    /// # Ok::<(), crux_core::type_generation::facet::TypeGenError>(())
    /// ```
    #[must_use]
    pub fn boltffi(mut self, boltffi: BoltFfi) -> Self {
        self.boltffi = Some(boltffi);
        self
    }

    /// Sets the range of the `typescript` dev dependency in the `package.json`
    /// that [`typescript`](Self::typescript) writes.
    ///
    /// The default is [`DEFAULT_TYPESCRIPT_VERSION`] (`^7.0.2`). The generated
    /// package builds with this TypeScript version, so use the range that
    /// your web shell uses. If the range is empty or has only whitespace,
    /// [`typescript`](Self::typescript) returns an error before it writes
    /// anything.
    ///
    /// ```rust
    /// # use crux_core::type_generation::facet::TypeRegistry;
    /// let typegen = TypeRegistry::new()
    ///     .build()?
    ///     .typescript_version("^7.1.0");
    /// # let _ = typegen;
    /// # Ok::<(), crux_core::type_generation::facet::TypeGenError>(())
    /// ```
    #[must_use]
    pub fn typescript_version(mut self, version: impl Into<String>) -> Self {
        self.typescript_version = version.into();
        self
    }

    /// The bridge is generated as part of `Core`, so asking for one without a
    /// `Core` to put it in is a mistake worth saying out loud — silently
    /// generating nothing would leave the shell with a missing constructor and
    /// no clue why.
    fn check_boltffi(&self) -> Result<(), TypeGenError> {
        if self.boltffi.is_none() {
            return Ok(());
        }

        let reason = if !self.handlers {
            Some("`without_effect_handlers()` turns the generated `Core` off")
        } else if !self.core {
            Some("`without_core()` turns the generated `Core` off")
        } else if self.app.is_none() {
            Some("no app was registered, so there is no `Core` to construct")
        } else if !self.emits_core() {
            Some("the first registered effect has no render variant, so no `Core` is generated")
        } else {
            None
        };

        reason.map_or(Ok(()), |reason| {
            Err(TypeGenError::Generation(format!(
                "`boltffi` generates the bridge the generated `Core` is built with, but {reason}"
            )))
        })
    }

    /// Whether the first registered effect has a render variant, which is what
    /// the `Core` plugin needs to emit anything.
    fn emits_core(&self) -> bool {
        self.effects
            .first()
            .is_some_and(|effect| effect.variants.iter().any(|variant| variant.render))
    }

    /// The plugin that emits `CoreBridge` and `Core`, if it should be emitted
    /// at all.
    ///
    /// `Core` is built on the dispatcher and names the app's `Event` and
    /// `ViewModel`, so it needs the handler API and a registered app.
    fn core_plugin(&self) -> Option<CorePlugin> {
        if !(self.handlers && self.core) {
            return None;
        }
        self.app
            .clone()
            .map(|app| CorePlugin::new(&self.effects, app, self.boltffi.clone()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An effect with one variant in the group `group`.
    fn effect_in_group(group: &str) -> EffectMeta {
        EffectMeta {
            effect: QualifiedTypeName::root("Effect".to_string()),
            variants: vec![EffectVariantMeta {
                index: 0,
                ident: "Get".to_string(),
                kind: None,
                output: None,
                render: false,
                doc: Vec::new(),
                group: Some(group.to_string()),
            }],
        }
    }

    /// The macro rejects these names first. The check here is for a call to
    /// `EffectBuilder::group` that does not come from the macro.
    #[test]
    fn a_group_name_must_be_upper_camel_case() {
        for (group, suggestion) in [
            ("HTTP", "use `Http`."),
            ("key_value", "use `KeyValue`."),
            ("", "use a name such as `Store`."),
        ] {
            let Err(TypeGenError::Generation(message)) =
                validate_groups(&Registry::new(), &[effect_in_group(group)])
            else {
                panic!("expected a generation error for `{group}`");
            };
            assert_eq!(
                message,
                format!(
                    "effect group `{group}` is not in upper camel case. A group name becomes part of a type name in the shell (`<Name>Handler`), so {suggestion}"
                )
            );
        }

        validate_groups(&Registry::new(), &[effect_in_group("Http")])
            .expect("`Http` is in upper camel case");
    }

    /// An effect with the variants `Get` in the group `group` and `Probe` in
    /// no group.
    fn effect_with_ungrouped_probe(group: &str) -> EffectMeta {
        let mut effect = effect_in_group(group);
        effect.variants.push(EffectVariantMeta {
            index: 1,
            ident: "Probe".to_string(),
            group: None,
            ..effect.variants[0].clone()
        });
        effect
    }

    /// In C#, the property of the group `Probe` and the method of the
    /// variant `Probe` would have the same name.
    #[test]
    fn a_group_cannot_have_the_name_of_a_variant_in_no_group() {
        let Err(TypeGenError::Generation(message)) =
            validate_groups(&Registry::new(), &[effect_with_ungrouped_probe("Probe")])
        else {
            panic!("expected a generation error for the group `Probe`");
        };
        assert_eq!(
            message,
            "effect group `Probe` has the same name as the variant `Probe`, which is in no group. In C#, the property of the group and the method of the variant would have the same name. Choose a different group name."
        );
    }

    /// `IGroupedEffectHandler` implements the methods of a group, so a group
    /// can have the name of one of its own variants.
    #[test]
    fn a_group_can_have_the_name_of_its_own_variant() {
        validate_groups(&Registry::new(), &[effect_with_ungrouped_probe("Get")])
            .expect("the group `Get` can contain the variant `Get`");
    }

    /// An effect in the namespace `Feature`, with one variant in the group
    /// `Store`.
    fn namespaced_effect_in_store() -> EffectMeta {
        EffectMeta {
            effect: QualifiedTypeName::namespaced("Feature".to_string(), "Effect".to_string()),
            ..effect_in_group("Store")
        }
    }

    /// A registry with one unit struct called `name`.
    fn registry_with(name: QualifiedTypeName) -> Registry {
        use facet_generate::reflection::format::{ContainerFormat, Doc};

        Registry::from([(name, ContainerFormat::UnitStruct(Doc::new()))])
    }

    /// The group handlers are written next to the effect enum, so a type in
    /// the namespace of the effect clashes with them.
    #[test]
    fn a_group_handler_clashes_with_a_type_in_the_namespace_of_the_effect() {
        let registry = registry_with(QualifiedTypeName::namespaced(
            "Feature".to_string(),
            "StoreHandler".to_string(),
        ));

        let Err(TypeGenError::Generation(message)) =
            validate_groups(&registry, &[namespaced_effect_in_store()])
        else {
            panic!("expected a generation error for `StoreHandler`");
        };
        assert_eq!(
            message,
            "effect group `Store` would generate `StoreHandler`, but a shared type has that name. Choose a different group name, or rename the type with `#[facet(rename = \"...\")]`."
        );
    }

    /// A type in another namespace is in another module of the generated
    /// code, so it does not clash with the group handlers.
    #[test]
    fn a_group_handler_does_not_clash_with_a_type_in_another_namespace() {
        let registry = registry_with(QualifiedTypeName::root("StoreHandler".to_string()));

        validate_groups(&registry, &[namespaced_effect_in_store()])
            .expect("a root `StoreHandler` does not clash with `Feature.StoreHandler`");
    }
}
