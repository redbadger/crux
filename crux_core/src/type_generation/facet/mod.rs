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
#[cfg(test)]
mod tests;

use std::{
    collections::HashMap,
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
    reflection::{
        RegistryBuilder,
        format::{Doc, FormatHolder, Namespace},
    },
};
use log::info;
use serde_json::json;
use thiserror::Error;

pub use self::app::AppMeta;
pub use self::boltffi::{BoltFfi, CSharpFfi, KotlinFfi, SwiftFfi, TypeScriptFfi};
pub use self::effects::{EffectBuilder, EffectMeta, EffectVariantMeta};
use self::plugins::{
    CSHARP_DISPATCH_EXTENSIONS, CorePlugin, EffectHandlerPlugin, FFI_BRIDGE_FILE,
    OperationKindPlugin, RootEffect,
};
use crate::{App, EffectFFI};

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

/// Registers the types of an effect enum, and records the metadata of the effect.
///
/// `#[effect(facet_typegen)]` implements this trait for the effect enum, and
/// [`TypeRegistry::register_app`] calls it. Do not call `register_types` yourself.
/// Register the app with [`TypeRegistry::register_app`] instead.
pub trait Export {
    /// Register types with the type registry.
    /// # Errors
    /// Returns a [`TypeGenError`] if the type generation fails.
    #[doc(hidden)]
    fn register_types(registry: &mut TypeRegistry) -> Result<&mut TypeRegistry, TypeGenError>;

    /// SPIKE: nested effects. Pins the types of each nested app to its namespace, at
    /// every depth, but does not register them.
    ///
    /// [`TypeRegistry::register_app`] calls this method before it registers anything. Each
    /// pin then comes before the first type that refers to the pinned type, whatever the
    /// order of registration. For an effect with a nested variant, `#[effect(facet_typegen)]`
    /// implements this method. The default does nothing.
    /// # Errors
    /// Returns a [`TypeGenError`] if a pin fails.
    #[doc(hidden)]
    fn pin_types(registry: &mut TypeRegistry) -> Result<&mut TypeRegistry, TypeGenError> {
        Ok(registry)
    }
}

impl Export for () {
    fn register_types(registry: &mut TypeRegistry) -> Result<&mut TypeRegistry, TypeGenError> {
        Ok(registry)
    }
}

/// Names that the generated handler API uses in the namespace of the app's
/// effect. A registered type with one of these names in that namespace would
/// be silently shadowed, so [`TypeRegistry::build`] rejects it instead.
const EFFECT_TYPE_NAMES: &[&str] = &[
    "OperationKind",
    "EffectHandler",
    "IEffectHandler",
    "EffectSink",
    "IEffectSink",
    "EffectDispatcher",
];

/// Names that the generated `Core` and its bridge use in the namespace of
/// `Request`, which is ROOT. [`TypeRegistry::build`] rejects a registered type
/// with one of these names in that namespace.
const REQUEST_TYPE_NAMES: &[&str] = &[
    "Core",
    "CoreBridge",
    "ICoreBridge",
    // The C# class of the `Dispatch(request)` extension method.
    CSHARP_DISPATCH_EXTENSIONS,
    // Only emitted when `boltffi` is configured, but reserved unconditionally:
    // whether a shared type clashes should not depend on how the shell is
    // wired up. The type is named like the file it is written into.
    FFI_BRIDGE_FILE,
];

/// The range of the `typescript` dev dependency in the `package.json` that
/// [`CodeGenerator::typescript`] writes, unless the app sets a different range
/// with [`CodeGenerator::typescript_version`].
pub const DEFAULT_TYPESCRIPT_VERSION: &str = "^7.0.2";

/// The version of `@boltffi/runtime` in the generated TypeScript package.
///
/// [`CodeGenerator::typescript`] adds this dependency to the `package.json`
/// when [`BoltFfi`] names a TypeScript package. An app can set a different
/// version with [`BoltFfi::typescript_runtime`].
///
/// `boltffi pack wasm` writes the wasm package with `@boltffi/runtime` at
/// `*`. Without this dependency, an install of the generated package takes
/// the newest runtime. If that runtime has a different `WASM_ABI_VERSION`
/// from the `boltffi` crate that built the wasm, the module fails to load.
///
/// This version must be the version of `boltffi` that Crux pins and tests
/// with (`boltffi_version` in `lib.just`). The test
/// `the_default_runtime_is_the_boltffi_version_of_the_repository` and
/// `just check-versions` fail if the two are different, so change both in
/// the same upgrade. The dependency can go when `boltffi pack` writes an
/// exact runtime version that always matches the crate.
///
/// Upstream issue: <https://github.com/boltffi/boltffi/issues/1125>
pub const DEFAULT_BOLTFFI_RUNTIME_VERSION: &str = "0.32.1";

/// Names that the generated shell API claims only when a variant of the
/// effect is in a handler group: the Swift protocol and the C# interface that
/// forward the methods of each group. An app without groups can still use
/// them.
///
/// The TypeScript function `groupedEffectHandler` is a value, not a type. Its
/// name is in lower camel case, and the names of Rust types are in upper camel
/// case, so it needs no check.
const GROUPED_TYPE_NAMES: &[&str] = &["GroupedEffectHandler", "IGroupedEffectHandler"];

/// The TypeScript utility type in the signature of `groupedEffectHandler`. A
/// shared type with this name would hide it, and the generated code would not
/// compile.
const TYPESCRIPT_PICK: &str = "Pick";

pub struct TypeRegistry {
    builder: RegistryBuilder,
    effects: Vec<EffectMeta>,
    app: Option<AppMeta>,
    /// The registry name of the FFI enum of the app's effect, which
    /// [`register_app`](TypeRegistry::register_app) records.
    effect: Option<QualifiedTypeName>,
    /// The registry name of the `Request` that carries the app's effect, which
    /// [`register_app`](TypeRegistry::register_app) records.
    request: Option<QualifiedTypeName>,
    /// The namespace in which [`register_type`](TypeRegistry::register_type) adds a type, if
    /// it is not ROOT. See [`TypeRegistry::register_in_namespace_of`].
    namespace: Option<Namespace>,
    /// SPIKE: nested effects. The namespace of each type that
    /// [`pin_in_namespace`](TypeRegistry::pin_in_namespace) pinned, by Rust type name. The
    /// error for a second pin to a different namespace names the first.
    pins: HashMap<&'static str, String>,
}

pub struct CodeGenerator {
    registry: Registry,
    effects: Arc<[EffectMeta]>,
    app: Option<AppMeta>,
    /// The app's effect and its `Request`, or `None` if no app is registered.
    root_effect: Option<RootEffect>,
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
            effect: None,
            request: None,
            namespace: None,
            pins: HashMap::new(),
        }
    }

    /// Registers all the types of app `A` that the shell uses.
    ///
    /// This method is the one way to register an app and its effect. It registers the `Event`,
    /// the `ViewModel` and the effect of `A`, the operations of the effect and their outputs,
    /// and the `Request` and `Requests` types of the bridge. It also records the `Event` and
    /// the `ViewModel` as an [`AppMeta`]. The generated `Core` names them in its signatures.
    ///
    /// A `TypeRegistry` holds one app. To generate the types of a second app, use a second
    /// `TypeRegistry`.
    ///
    /// SPIKE: nested effects. If the effect of `A` nests the effect of a child app, this method
    /// also registers the types of the child, in the namespace that the
    /// `#[effect(nested(...))]` of the variant gives. Before it registers anything, it pins the
    /// types of every nested app, at every depth, with [`Export::pin_types`]. Each child type
    /// then has its namespace before any type refers to it, for example an operation of the
    /// host or of another nested app. If a child type has its own `fg::namespace`, the variant must give the same
    /// namespace, else this method returns an error. If you register a child app with no
    /// namespace attributes alone, with this method, its types are in ROOT, as the types of any
    /// app are.
    ///
    /// Call this method before [`build`](Self::build). Usually, the codegen binary of the
    /// shared crate calls it. See
    /// [Type generation](https://redbadger.github.io/crux/part-4/typegen.html) in the Crux
    /// book.
    ///
    /// # Errors
    /// Returns a [`TypeGenError`] if the registry already holds an app, or if the type
    /// registration fails.
    pub fn register_app<'a, A: App>(&mut self) -> Result<&mut Self, TypeGenError>
    where
        A::Effect: Export + EffectFFI,
        <A::Effect as EffectFFI>::Ffi: Facet<'a>,
        A::Event: Facet<'a>,
        A::ViewModel: Facet<'a> + 'static,
    {
        // The generated `Core` and the bridge types have fixed names, so one set of generated
        // types can serve only one app.
        if self.app.is_some() {
            return Err(TypeGenError::Generation(format!(
                "a TypeRegistry holds one app, but `{}` is the second app registered. \
                 Use a second TypeRegistry to generate the types of a second app.",
                std::any::type_name::<A>()
            )));
        }

        // SPIKE: nested effects. Pin the types of every nested app before anything refers
        // to them.
        A::Effect::pin_types(self)?;
        A::Effect::register_types(self)?;

        // Reflection gives each generic type one set of type arguments, so the registry can
        // hold only one `Request<_>`: the one of the app's effect.
        self.register_type::<crate::bridge::Request<<A::Effect as EffectFFI>::Ffi>>()?
            .register_type::<crate::bridge::Requests<<A::Effect as EffectFFI>::Ffi>>()?;
        self.effect = Some(self.named_type::<<A::Effect as EffectFFI>::Ffi>("effect")?);
        self.request = Some(
            self.named_type::<crate::bridge::Request<<A::Effect as EffectFFI>::Ffi>>("request")?,
        );

        self.register_type::<A::Event>()?
            .register_type::<A::ViewModel>()?;

        let event = self.named_type::<A::Event>("event")?;
        let view_model = self.named_type::<A::ViewModel>("view model")?;
        self.app = Some(AppMeta { event, view_model });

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
            let hint = self.two_namespaces_hint(&e);
            TypeGenError::Generation(format!(
                "couldn't register type {}: {hint}{e}",
                std::any::type_name::<T>()
            ))
        })?;

        Ok(self)
    }

    /// What to do about a `TwoNamespaces` error from facet-generate, in Crux
    /// terms, followed by "Cause: ". Empty for any other error.
    ///
    /// The facet-generate message ends with advice to call
    /// `RegistryBuilder::pin_type_in`, which a Crux app can't do.
    fn two_namespaces_hint(&self, error: &facet_generate::Error) -> String {
        let facet_generate::Error::TwoNamespaces {
            rust_path,
            first,
            second,
            ..
        } = error
        else {
            return String::new();
        };
        // SPIKE: nested effects. A pin comes only from a nested effect.
        let nested = if self.pins.is_empty() {
            ""
        } else {
            " A type that both a nested app and its host use needs a namespace of its own."
        };
        format!(
            "`{rust_path}` is in two namespaces, `{first}` and `{second}`, because types in both \
             refer to it. Give it a namespace of its own with \
             `#[facet(fg::namespace = \"...\")]`.{nested} Cause: "
        )
    }

    /// SPIKE: nested effects. Gives `T` the namespace `namespace`, as a
    /// `#[facet(fg::namespace = "...")]` on `T` does, but does not register `T`.
    ///
    /// The [`Export::pin_types`] that `#[effect(facet_typegen)]` generates calls this
    /// method for each variant marked `#[effect(nested)]`. It pins the FFI enum of the
    /// child effect and, with `nested(app = ...)`, the `Event` and the `ViewModel` of
    /// the child app. Do not call it yourself.
    ///
    /// A second pin of `T` to the same namespace has no effect. The pins of a tree of
    /// nested apps run more than once, because [`register_app`](Self::register_app) and
    /// each `Export::register_types` call `pin_types`.
    ///
    /// The pin wins over the namespace of a field or an effect that refers to `T`.
    /// The types that `T` refers to, and that have no namespace of their own, go
    /// in `namespace` too. If `T` has its own `fg::namespace`, the pin must give
    /// the same namespace.
    ///
    /// If `T` is a collection, such as `Vec<Item>` or `Option<Item>`, the pin goes to
    /// each struct or enum in it (here `Item`). If `T` holds no struct or enum, for
    /// example `()` or `Vec<u8>`, there is nothing to put in a namespace, and this
    /// method does nothing.
    ///
    /// Pin a type before the registry reaches it.
    ///
    /// # Errors
    /// Returns a [`TypeGenError`] in these cases:
    /// - `T` has its own `fg::namespace`, with a different namespace.
    /// - `T` has a pin to a different namespace.
    /// - The registry already reached `T` in a different namespace.
    /// - `namespace` is not a valid identifier.
    ///
    /// The message tells what to change in the `#[effect(nested(...))]` of the
    /// host or in the child app. It names the type `name`, which is the type that
    /// the user wrote. For the FFI enum of a child effect, that is the child
    /// effect.
    #[doc(hidden)]
    pub fn pin_in_namespace<'a, T: Facet<'a>>(
        &mut self,
        namespace: &str,
        name: &str,
    ) -> Result<&mut Self, TypeGenError> {
        // A type that holds no struct or enum, such as `()` or `Vec<u8>`, has nothing to
        // put in a namespace. `pin_type_in` takes the builder and returns an error for it,
        // so check first. If `format_of` fails, the pin gives the error.
        let format = self.builder.format_of::<T>().ok();
        if format.as_ref().is_some_and(|format| !names_a_type(format)) {
            return Ok(self);
        }
        // For `Vec<Item>`, the pin goes to `Item`, and an error is about `Item`.
        let held = format
            .as_ref()
            .is_some_and(|format| !matches!(format, Format::TypeName(_)));
        let type_name = std::any::type_name::<T>();
        let builder = std::mem::take(&mut self.builder);
        self.builder = builder.pin_type_in::<T>(namespace).map_err(|e| {
            let pin = Pin {
                type_name,
                name,
                own: own_namespace(T::SHAPE),
                held,
                namespace,
            };
            self.pin_error(&pin, &e)
        })?;
        self.pins.insert(type_name, namespace.to_string());

        Ok(self)
    }

    /// SPIKE: nested effects. The error for the pin `pin` that facet-generate
    /// rejected with `cause`.
    ///
    /// The cause tells a facet-generate user to call `RegistryBuilder::pin_type_in`,
    /// which a Crux app can't do. So the message starts with the change to make in
    /// Crux terms, and keeps the cause after it.
    fn pin_error(&self, pin: &Pin<'_>, cause: &facet_generate::Error) -> TypeGenError {
        let Pin {
            type_name,
            name,
            own,
            held,
            namespace,
        } = pin;
        let remedy = match cause {
            facet_generate::Error::TwoNamespaces {
                rust_path,
                first,
                second,
                ..
            } => {
                let earlier = self.pins.get(type_name);
                if *held && earlier.is_none() {
                    let reached = if first.as_str() == *namespace {
                        second
                    } else {
                        first
                    };
                    // The type that conflicts is in a collection, for example the `Item` of
                    // `Vec<Item>`. Its own `fg::namespace`, or a type of another nested app,
                    // can put it in the other namespace. A struct around the collection
                    // gets the pin, and the type in the collection keeps its own namespace.
                    return TypeGenError::Generation(format!(
                        "`{rust_path}`, which `{name}` holds, can't go in the namespace \
                         `{namespace}`, because it is already in the namespace `{reached}`. \
                         Make the `Event` or the `ViewModel` of the nested app a struct with a \
                         field of type `{name}`, and give `{rust_path}` a namespace of its own \
                         with `#[facet(fg::namespace = \"...\")]`. Cause: {cause}"
                    ));
                }
                match (own.clone(), earlier) {
                    (Some(Namespace::Named(own)), _) => format!(
                        "`{name}` has its own namespace `{own}`, but the host puts it in the \
                         namespace `{namespace}`. Use `#[effect(nested(namespace = \"{own}\"))]` \
                         on the host, or remove the `fg::namespace` attribute from the type."
                    ),
                    (Some(Namespace::Root), _) => format!(
                        "`{name}` has its own `#[facet(fg::namespace)]`, which puts it in ROOT, \
                         but the host puts it in the namespace `{namespace}`. Remove the \
                         `fg::namespace` attribute from the type."
                    ),
                    (None, Some(earlier)) => format!(
                        "`{name}` is in two nested effects, in the namespaces `{earlier}` and \
                         `{namespace}`. If two `#[effect(nested(...))]` variants hold the same \
                         app or effect, give both the same `namespace = \"...\"`."
                    ),
                    (None, None) => {
                        let reached = if first.as_str() == *namespace {
                            second
                        } else {
                            first
                        };
                        if self.pins.values().any(|pinned| pinned == reached) {
                            // The other namespace is one that a pin gave. So the types of
                            // two nested apps hold the type that conflicts, for example
                            // through `Vec<Item>` in one and `Option<Item>` in the other.
                            format!(
                                "`{rust_path}` is in two nested apps, in the namespaces \
                                 `{reached}` and `{namespace}`, because types of both refer to \
                                 it. Give it a namespace of its own with \
                                 `#[facet(fg::namespace = \"...\")]`."
                            )
                        } else {
                            // `register_app` pins every nested app before it registers
                            // anything, so a type registered before `register_app` comes here.
                            format!(
                                "the host can't put `{name}` in the namespace `{namespace}`, \
                                 because the registry already holds it in the namespace \
                                 `{reached}`. A call to `register_type` before `register_app` \
                                 can do this. Call `register_app` first, or give the type the \
                                 attribute `#[facet(fg::namespace = \"{namespace}\")]`."
                            )
                        }
                    }
                }
            }
            _ => format!("couldn't put `{name}` in the namespace `{namespace}`."),
        };
        TypeGenError::Generation(format!("{remedy} Cause: {cause}"))
    }

    /// Calls `register`, and puts each type that it registers in the namespace of the effect
    /// enum `E`.
    ///
    /// `#[effect(facet_typegen)]` calls this method to register each operation and its output.
    /// You do not need to call it yourself. Each type has one namespace in the registry. `E`
    /// refers to its operations from its own namespace, so an operation or an output with no
    /// namespace of its own goes into that namespace too.
    ///
    /// A type with its own `#[facet(fg::namespace)]` keeps it. The capability crates use this:
    /// `RenderOperation` is in the `crux_core` namespace, and the operations and outputs of
    /// `crux_http`, `crux_kv` and `crux_time` are each in a namespace named after their crate.
    /// Each of these types then has one home, so effects in different namespaces can carry the
    /// same operation. Each language generates one module for each namespace, and a shell
    /// imports the module of each capability that it uses.
    ///
    /// A custom capability crate can do the same. Put `#[facet(fg::namespace = "...")]` on each
    /// operation and on each output, because the registry adds an operation and its output
    /// separately. A type inside them, for example the type of a field, gets the namespace of
    /// the type that holds it.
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
    /// `#[effect(facet_typegen)]` calls this method. Do not call it yourself: register the
    /// app with [`register_app`](Self::register_app). If an effect is recorded but no app is
    /// registered, [`build`](Self::build) returns an error.
    ///
    /// Register `E` with [`register_type`](Self::register_type)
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
    #[doc(hidden)]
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

        // SPIKE: nested effects. The doc comment of each variant, for the
        // nested variants.
        let variant_docs = match E::SHAPE.ty {
            facet::Type::User(facet::UserType::Enum(ref enum_type)) => enum_type
                .variants
                .iter()
                .map(|variant| Doc::from(variant.doc).comments().to_vec())
                .collect(),
            _ => Vec::new(),
        };

        Ok(EffectBuilder::new(self, name, variant_docs))
    }

    /// Builds the type registry and returns a [`CodeGenerator`] instance.
    /// # Errors
    /// Returns a [`TypeGenError`] if the type registration fails, if an effect
    /// is registered without [`register_app`](Self::register_app), if an effect
    /// other than the effect of the app is registered (SPIKE: nested effects,
    /// except an effect that the effect of the app nests), or if a registered
    /// type or effect variant claims a name that is already taken.
    pub fn build(&mut self) -> Result<CodeGenerator, TypeGenError> {
        if let Some(effect) = self.effects.first()
            && self.effect.is_none()
        {
            return Err(TypeGenError::Generation(format!(
                "the effect `{}` is registered, but no app is. \
                 Register the app that uses the effect with `TypeRegistry::register_app`.",
                effect.effect
            )));
        }
        // SPIKE: nested effects. A nested effect records its metadata before its
        // host does, and the plugins treat the first effect as the root one.
        if let Some(root) = &self.effect
            && let Some(index) = self
                .effects
                .iter()
                .position(|effect| &effect.effect == root)
        {
            let root = self.effects.remove(index);
            self.effects.insert(0, root);
        }
        if let Some(stray) = stray_effect(&self.effects) {
            return Err(TypeGenError::Generation(format!(
                "a TypeRegistry holds one effect, but the effects `{}` and `{}` are registered. \
                 Register only the effect of the app, with `TypeRegistry::register_app`.",
                self.effects[0].effect, stray.effect
            )));
        }
        let effects: Arc<[EffectMeta]> = std::mem::take(&mut self.effects).into();

        let builder = std::mem::take(&mut self.builder);
        let registry = builder
            .build()
            .map_err(|e| TypeGenError::Generation(e.to_string()))?;

        let root_effect = root_effect(
            &registry,
            &effects,
            self.effect.as_ref(),
            self.request.as_ref(),
        );
        if !effects.is_empty() {
            validate_names(&registry, &effects, root_effect.as_ref())?;
            validate_nested_namespaces(&effects)?;
        }

        Ok(CodeGenerator {
            registry,
            effects,
            app: self.app.clone(),
            root_effect,
            handlers: true,
            core: true,
            typescript_version: DEFAULT_TYPESCRIPT_VERSION.to_string(),
            boltffi: None,
        })
    }
}

/// The first effect after the root effect that is not nested in it, or `None`.
///
/// SPIKE: nested effects. A registry holds one effect, the root effect, which
/// is first. It can also hold the effects that the root effect nests, at any
/// depth, because the plugins emit their handler APIs too. Any other effect is
/// a second app's effect, which a registry does not hold.
fn stray_effect(effects: &[EffectMeta]) -> Option<&EffectMeta> {
    let (root, rest) = effects.split_first()?;
    let mut reachable = vec![&root.effect];
    let mut next = 0;
    while let Some(effect) = reachable.get(next).copied() {
        next += 1;
        let Some(meta) = effects.iter().find(|meta| &meta.effect == effect) else {
            continue;
        };
        for child in meta
            .variants
            .iter()
            .filter_map(|variant| variant.nested.as_ref())
        {
            if !reachable.contains(&child) {
                reachable.push(child);
            }
        }
    }
    rest.iter()
        .find(|effect| !reachable.contains(&&effect.effect))
}

/// The app's effect and its `Request`, from the registry names that
/// [`TypeRegistry::register_app`] records. Returns `None` if a name is missing,
/// or if no metadata is recorded for the effect.
fn root_effect(
    registry: &Registry,
    effects: &[EffectMeta],
    effect: Option<&QualifiedTypeName>,
    request: Option<&QualifiedTypeName>,
) -> Option<RootEffect> {
    let effect = effects.iter().find(|meta| Some(&meta.effect) == effect)?;
    RootEffect::new(registry, effect, request?)
}

/// SPIKE: nested effects. What [`TypeRegistry::pin_error`] needs to know about
/// a pin that failed.
struct Pin<'a> {
    /// The Rust name of the pinned type, the key of `TypeRegistry::pins`.
    type_name: &'a str,
    /// The name of the type that the user wrote, for the message.
    name: &'a str,
    /// The own `fg::namespace` of the pinned type, if it has one.
    own: Option<Namespace>,
    /// Whether the pinned type is a collection, so that the pin goes to the structs
    /// and enums in it.
    held: bool,
    /// The namespace of the pin.
    namespace: &'a str,
}

/// SPIKE: nested effects. Whether `format` refers to a struct or an enum, at any
/// depth.
fn names_a_type(format: &Format) -> bool {
    let mut found = false;
    format.visit(&mut |format| found |= matches!(format, Format::TypeName(_)));
    found
}

/// SPIKE: nested effects. The own `fg::namespace` of `shape`, or `None` if
/// it doesn't have one. `#[facet(fg::namespace)]` gives ROOT.
fn own_namespace(shape: &facet::Shape) -> Option<Namespace> {
    shape
        .attributes
        .iter()
        .find_map(|attr| match attr.get_as::<facet_generate_attrs::Attr>() {
            Some(facet_generate_attrs::Attr::Namespace(Some(name))) => {
                Some(Namespace::Named((*name).to_string()))
            }
            Some(facet_generate_attrs::Attr::Namespace(None)) => Some(Namespace::Root),
            _ => None,
        })
}

/// SPIKE: nested effects. Rejects two effects in one namespace, if any effect
/// is nested. The plugins emit the handler API once in each namespace, so the
/// second effect would get none. `EffectBuilder::nested` already rejects a
/// child in the namespace of its host. This check also finds a grandchild in
/// the namespace of the host, and two children in one namespace.
fn validate_nested_namespaces(effects: &[EffectMeta]) -> Result<(), TypeGenError> {
    let nested = effects
        .iter()
        .flat_map(|effect| &effect.variants)
        .any(|variant| variant.nested.is_some());
    if !nested {
        return Ok(());
    }
    for (index, effect) in effects.iter().enumerate() {
        if let Some(other) = effects[..index]
            .iter()
            .find(|other| other.effect.namespace == effect.effect.namespace)
        {
            return Err(TypeGenError::Generation(format!(
                "the effects `{}` and `{}` are both in the namespace `{}`. \
                 A nested effect needs its own namespace. Give each nested variant a \
                 different one with `#[effect(nested(namespace = \"...\"))]`. If a child effect \
                 has its own `fg::namespace` attribute, change that attribute too.",
                other.effect.name, effect.effect.name, effect.effect.namespace
            )));
        }
    }
    Ok(())
}

/// Rejects registered types and effect variants that would collide with the
/// generated effect handler API.
fn validate_names(
    registry: &Registry,
    effects: &[EffectMeta],
    root_effect: Option<&RootEffect>,
) -> Result<(), TypeGenError> {
    if effects.is_empty() {
        return Ok(());
    }

    for name in registry.keys() {
        // SPIKE: nested effects. The Swift plugins emit the handler API in the
        // namespace of every effect.
        let claimed = (effects
            .iter()
            .any(|effect| effect.effect.namespace == name.namespace)
            && EFFECT_TYPE_NAMES.contains(&name.name.as_str()))
            || root_effect.is_some_and(|root_effect| {
                name.namespace == root_effect.request.namespace
                    && REQUEST_TYPE_NAMES.contains(&name.name.as_str())
            });
        if claimed {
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

/// Whether the installer writes the serialization runtime. It does not if an
/// external package provides the `serde` namespace.
fn writes_runtime(config: &Config) -> bool {
    !config
        .external_packages
        .iter()
        .any(|package| package.for_namespace == "serde")
}

/// Makes the folder at `path` if there is none, and removes everything in it.
fn empty_dir(path: &Path) -> Result<(), TypeGenError> {
    fs::create_dir_all(path)?;
    for entry in fs::read_dir(path)? {
        remove_if_present(&entry?.path())?;
    }
    Ok(())
}

/// Empties the folder at `path`, which the npm package `package_name` replaces.
///
/// A folder with files must have the `package.json` of an earlier run. Without
/// this check, a wrong output directory, for example the folder of the shell,
/// loses the files of the user.
fn empty_npm_package_dir(path: &Path, package_name: &str) -> Result<(), TypeGenError> {
    fs::create_dir_all(path)?;
    let has_files = fs::read_dir(path)?.next().is_some();
    if has_files && !is_npm_package(path, package_name) {
        return Err(TypeGenError::Generation(format!(
            "the output directory `{}` is not empty, and it doesn't have the `package.json` of \
             an earlier `{package_name}` package. TypeScript type generation deletes everything \
             in its output directory, so choose a different directory, or empty this one",
            path.display()
        )));
    }
    empty_dir(path)
}

/// Whether the folder at `path` has a `package.json` with the name
/// `package_name`.
fn is_npm_package(path: &Path, package_name: &str) -> bool {
    fs::read(path.join("package.json"))
        .ok()
        .and_then(|manifest| serde_json::from_slice::<serde_json::Value>(&manifest).ok())
        .is_some_and(|manifest| manifest["name"] == package_name)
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
/// If the effect has groups, a registered type cannot have a name in
/// [`GROUPED_TYPE_NAMES`], or the name [`TYPESCRIPT_PICK`].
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
                    "variant `{}` of effect `{effect_name}` carries the render operation, so it cannot be in a group. The generated `Core` handles it. Remove its `#[typegen(group = ...)]`.",
                    variant.ident
                )));
            }
            if seen.contains(&group) {
                continue;
            }
            seen.push(group);

            if !upper_camel(group) {
                // The same suggestion as `#[typegen(group = ...)]` gives.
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
                if EFFECT_TYPE_NAMES.contains(&handler.as_str())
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
        if !seen.is_empty() && registered(namespace, TYPESCRIPT_PICK) {
            return Err(TypeGenError::Generation(format!(
                "when an effect has groups, the generated TypeScript uses the utility type `{TYPESCRIPT_PICK}`, so a shared type cannot be called that. Rename the type with `#[facet(rename = \"...\")]`."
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

#[cfg(test)]
impl TypeRegistry {
    /// Records the metadata of the effect enum `E` as the root effect, but registers no app.
    ///
    /// Tests use this method to make an effect by hand, with names that
    /// `#[effect(facet_typegen)]` does not make, and to give it to the plugins.
    pub(crate) fn register_root_effect<'a, E: Facet<'a>>(
        &mut self,
    ) -> Result<EffectBuilder<'_>, TypeGenError> {
        self.effect = Some(self.named_type::<E>("effect")?);
        self.register_effect::<E>()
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
    /// Before it generates, this function deletes everything in the
    /// `<package_name>` folder of the output directory, so keep your own files
    /// out of it.
    ///
    /// # Errors
    /// Errors that can occur during type generation.
    pub fn swift(&self, config: &Config) -> Result<(), TypeGenError> {
        info!("Generating Swift types");
        // SPIKE: nested effects. Only the Swift `Core` handles a nested render.
        self.check_boltffi(true)?;
        let path = config.out_dir.join(&config.package_name);

        // remove the package of an earlier run, so that no file stays that this run does not write
        empty_dir(&path)?;

        let mut installer = swift::Installer::new(&config.package_name, &path)
            .plugin(BincodePlugin)
            .plugin(OperationKindPlugin::new(&self.effects));
        if self.handlers {
            installer = installer.plugin(self.handler_plugin());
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
    /// Before it generates, this function deletes the folder of the package
    /// and the folder of the runtime (`com/novi`) in the output directory, so
    /// keep your own files out of them. The runtime folder stays if an external
    /// package provides the runtime.
    ///
    /// # Errors
    /// Errors that can occur during type generation.
    pub fn kotlin(&self, config: &Config) -> Result<(), TypeGenError> {
        info!("Generating Kotlin types");
        self.check_boltffi(false)?;
        self.reject_nested_effects("Kotlin")?;
        fs::create_dir_all(&config.out_dir)?;

        let package_path = config.package_name.replace('.', "/");

        // remove any existing generated shared types, this ensures that we remove no longer used types
        fs::remove_dir_all(config.out_dir.join(&package_path)).unwrap_or(());
        if writes_runtime(config) {
            remove_if_present(&config.out_dir.join("com/novi"))?;
        }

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
            installer = installer.plugin(self.handler_plugin());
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
    /// Before it generates, this function deletes the folder of the package
    /// and the folder of the runtime (`Facet/Runtime`) in the output directory,
    /// so keep your own files out of them. The runtime folder stays if an
    /// external package provides the runtime.
    ///
    /// # Errors
    /// Errors that can occur during type generation.
    pub fn csharp(&self, config: &Config) -> Result<(), TypeGenError> {
        info!("Generating C# types");
        self.check_boltffi(false)?;
        self.reject_nested_effects("C#")?;
        fs::create_dir_all(&config.out_dir)?;

        let package_path = config.package_name.replace('.', "/");

        // remove any existing generated shared types, this ensures that we remove no longer used types
        fs::remove_dir_all(config.out_dir.join(&package_path)).unwrap_or(());
        if writes_runtime(config) {
            remove_if_present(&config.out_dir.join("Facet/Runtime"))?;
        }

        let mut installer = csharp::Installer::new(&config.package_name, &config.out_dir)
            .plugin(BincodePlugin)
            .plugin(OperationKindPlugin::new(&self.effects));
        if self.handlers {
            installer = installer.plugin(self.handler_plugin());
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
    /// Before it generates, this function deletes everything in the output
    /// directory, so keep your own files out of it. Then no module of an
    /// earlier run stays, a lockfile from an earlier build cannot stop
    /// `pnpm install` (for example a frozen install on CI), and
    /// `tsc --build` always emits the modules again.
    ///
    /// If the output directory has files, it must also have a `package.json`
    /// with the name `<package_name>`, which an earlier run writes. If it
    /// doesn't, this function returns [`TypeGenError::Generation`] and doesn't
    /// delete anything.
    ///
    /// If [`BoltFfi`] names a TypeScript package, the `package.json` also
    /// depends on that package and on `@boltffi/runtime`, at
    /// [`DEFAULT_BOLTFFI_RUNTIME_VERSION`] or the version that
    /// [`BoltFfi::typescript_runtime`] sets. The package that `boltffi pack
    /// wasm` writes accepts any version of the runtime. The direct dependency
    /// makes the package manager install a runtime with the same wasm ABI as
    /// the `boltffi` crate.
    ///
    /// # Errors
    /// Errors that can occur during type generation, including
    /// [`TypeGenError::CommandFailed`] if `pnpm install` fails or `tsc`
    /// rejects the generated package. If the version that
    /// [`BoltFfi::typescript_runtime`] sets is empty or has only whitespace,
    /// this function returns [`TypeGenError::Generation`] before it writes
    /// anything.
    pub fn typescript(&self, config: &Config) -> Result<(), TypeGenError> {
        info!("Generating TypeScript types");
        self.check_boltffi(false)?;
        self.reject_nested_effects("TypeScript")?;
        if let Some(boltffi) = &self.boltffi
            && boltffi.typescript_ffi().is_some()
            && boltffi.typescript_runtime_version().trim().is_empty()
        {
            return Err(TypeGenError::Generation(
                "`BoltFfi::typescript_runtime` sets an empty version of `@boltffi/runtime`"
                    .to_string(),
            ));
        }
        let output_dir = &config.out_dir;

        // Remove the package of an earlier run. A module that this run does
        // not write must not stay, a stale lockfile fails a frozen install,
        // and a stale build info file can make `tsc --build` skip the emit.
        empty_npm_package_dir(output_dir, &config.package_name)?;

        let mut installer = typescript::Installer::new(&config.package_name, output_dir)
            .typescript_version(&self.typescript_version)
            .plugin(BincodePlugin)
            .plugin(OperationKindPlugin::new(&self.effects));
        if self.handlers {
            installer = installer.plugin(self.handler_plugin());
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

    /// The `Event` and `ViewModel` of the registered app, or `None` if no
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
    ///
    /// SPIKE: nested effects. `nested_render` tells if the `Core` of the
    /// language handles a render of a nested effect. It must match what the
    /// language's `Core` plugin emits: only Swift passes `true`.
    fn check_boltffi(&self, nested_render: bool) -> Result<(), TypeGenError> {
        if self.boltffi.is_none() {
            return Ok(());
        }

        let reason = if !self.handlers {
            Some("`without_effect_handlers()` turns the generated `Core` off")
        } else if !self.core {
            Some("`without_core()` turns the generated `Core` off")
        } else if self.app.is_none() || self.root_effect.is_none() {
            Some("no app was registered, so there is no `Core` to construct")
        } else if !self.emits_core(nested_render) {
            Some(if nested_render {
                "the effect of the app has no render variant, and no nested effect has one, so no `Core` is generated"
            } else {
                "the effect of the app has no render variant, so no `Core` is generated"
            })
        } else {
            None
        };

        reason.map_or(Ok(()), |reason| {
            Err(TypeGenError::Generation(format!(
                "`boltffi` generates the bridge the generated `Core` is built with, but {reason}"
            )))
        })
    }

    /// Whether the app's effect has a render variant, or (SPIKE: nested effects,
    /// with `nested_render`) a nested effect has one at any depth. The `Core`
    /// plugin needs one of them to emit anything.
    fn emits_core(&self, nested_render: bool) -> bool {
        self.effects.first().is_some_and(|effect| {
            if nested_render {
                !effect.render_paths(&self.effects).is_empty()
            } else {
                effect.variants.iter().any(|variant| variant.render)
            }
        })
    }

    /// SPIKE: nested effects. Only the Swift plugins support a nested effect.
    /// The plugins of the other languages would treat a nested variant as an
    /// operation, so `language` rejects it with an error.
    fn reject_nested_effects(&self, language: &str) -> Result<(), TypeGenError> {
        for effect in self.effects.iter() {
            if let Some(variant) = effect.variants.iter().find(|v| v.nested.is_some()) {
                return Err(TypeGenError::Generation(format!(
                    "nested effects are not supported in {language} yet: variant `{}` of effect `{}` is marked `#[effect(nested)]`",
                    variant.ident, effect.effect.name
                )));
            }
        }
        Ok(())
    }

    /// The plugin that emits the handler API.
    fn handler_plugin(&self) -> EffectHandlerPlugin {
        EffectHandlerPlugin::new(&self.effects, self.root_effect.clone())
    }

    /// The plugin that emits `CoreBridge` and `Core`.
    ///
    /// `Core` wraps the effect dispatcher and is emitted into the module where
    /// `Request` is defined. Returns `None` if either the app or the `Request`
    /// definition site is undefined, or if the handlers or `Core` are turned
    /// off.
    fn core_plugin(&self) -> Option<CorePlugin> {
        if !(self.handlers && self.core) {
            return None;
        }
        let app = self.app.clone()?;
        let root_effect = self.root_effect.clone()?;
        Some(CorePlugin::new(
            &self.effects,
            root_effect,
            app,
            self.boltffi.clone(),
        ))
    }
}
