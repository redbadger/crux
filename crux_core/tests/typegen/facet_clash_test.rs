use crux_core::{
    Command,
    macros::effect,
    render::RenderOperation,
    type_generation::facet::{
        BoltFfi, CodeGenerator, Config, PackageLocation, TypeGenError, TypeRegistry,
    },
};
use facet::Facet;

#[derive(Facet)]
#[repr(C)]
pub enum Event {
    None,
}

#[derive(Facet)]
pub struct ViewModel;

#[allow(clippy::unsafe_derive_deserialize)]
#[derive(Facet)]
pub struct OperationKind {
    pub whoops: String,
}

#[allow(clippy::unsafe_derive_deserialize)]
#[derive(Facet)]
pub struct Core {
    pub whoops: String,
}

#[allow(clippy::unsafe_derive_deserialize)]
#[derive(Facet)]
pub struct FfiBridge {
    pub whoops: String,
}

#[allow(clippy::unsafe_derive_deserialize)]
#[derive(Facet)]
pub struct EffectDispatcherExtensions {
    pub whoops: String,
}

#[allow(clippy::unsafe_derive_deserialize)]
#[derive(Facet)]
pub struct EffectHandler {
    pub ok: String,
}

/// Two modules, each with a type whose name generates the same way.
pub mod first {
    use facet::Facet;

    #[allow(clippy::unsafe_derive_deserialize)]
    #[derive(Facet)]
    pub struct Delete {
        pub key: String,
    }
}

pub mod second {
    use facet::Facet;

    #[allow(clippy::unsafe_derive_deserialize)]
    #[derive(Facet)]
    pub struct Delete {
        pub value: String,
    }
}

/// Reaches `second::Delete` through a field rather than registering it.
#[allow(clippy::unsafe_derive_deserialize)]
#[derive(Facet)]
pub struct Holder {
    pub inner: second::Delete,
}

#[effect(facet_typegen)]
pub enum Effect {
    Render(RenderOperation),
}

#[derive(Default)]
pub struct App;

impl crux_core::App for App {
    type Event = Event;
    type Model = ();
    type ViewModel = ViewModel;
    type Effect = Effect;

    fn update(&self, _event: Event, _model: &mut Self::Model) -> Command<Effect, Event> {
        Command::done()
    }

    fn view(&self, _model: &Self::Model) -> Self::ViewModel {
        ViewModel
    }
}

/// The languages that `generator` cannot generate, because two declarations of
/// one module have the same name. Each language has its error.
///
/// The generator checks the names before it writes a file, so this function also
/// checks that the module does not exist after an error.
pub fn name_errors(generator: &CodeGenerator) -> Vec<(&'static str, String)> {
    let dir = tempfile::tempdir().expect("should create a temp dir");
    let config = |language| Config::builder("Shared", dir.path().join(language)).build();
    let results = [
        (
            "swift",
            generator.swift(&config("swift")),
            "Shared/Sources/Shared/Shared.swift",
        ),
        (
            "kotlin",
            generator.kotlin(&config("kotlin")),
            "Shared/Shared.kt",
        ),
        (
            "csharp",
            generator.csharp(&config("csharp")),
            "Shared/Shared.cs",
        ),
        (
            "typescript",
            generator.typescript(&config("typescript")),
            "Shared.ts",
        ),
    ];

    results
        .into_iter()
        .filter_map(|(language, result, module)| {
            let written = dir.path().join(language).join(module).exists();
            match result {
                Ok(()) => {
                    assert!(written, "{language} should write {module}");
                    None
                }
                Err(TypeGenError::Generation(message)) => {
                    assert!(!written, "{language} should not write {module}");
                    Some((language, message))
                }
                Err(error) => panic!("{language}: {error}"),
            }
        })
        .collect()
}

/// Checks that exactly `languages` reject `generator`, each with a message that
/// contains `expected`.
#[track_caller]
pub fn assert_rejected_by(generator: &CodeGenerator, languages: &[&str], expected: &str) {
    let errors = name_errors(generator);
    let rejected: Vec<_> = errors.iter().map(|(language, _)| *language).collect();
    assert_eq!(rejected, languages, "{errors:?}");
    for (language, message) in errors {
        assert!(message.contains(expected), "{language}: {message}");
    }
}

const ALL: [&str; 4] = ["swift", "kotlin", "csharp", "typescript"];

/// The generator for [`App`] and the type `T`.
fn app_with<T: for<'a> Facet<'a>>() -> CodeGenerator {
    TypeRegistry::new()
        .register_app::<App>()
        .expect("should register the app")
        .register_type::<T>()
        .expect("should register the type")
        .build()
        .expect("should build the registry")
}

#[test]
fn a_type_cannot_be_called_operation_kind() {
    assert_rejected_by(
        &app_with::<OperationKind>(),
        &ALL,
        "type `OperationKind` in the root namespace has the same name as `OperationKind`, which \
         `OperationKindPlugin` declares",
    );
}

#[test]
fn a_type_cannot_be_called_core() {
    assert_rejected_by(
        &app_with::<Core>(),
        &ALL,
        "type `Core` in the root namespace has the same name as `Core`, which `CorePlugin` declares",
    );
}

/// A run that fails on the names does not remove the output of an earlier run.
#[test]
fn a_name_error_leaves_the_earlier_output() {
    let dir = tempfile::tempdir().expect("should create a temp dir");
    let earlier = [
        "swift/Shared/Sources/Shared/Shared.swift",
        "kotlin/Shared/Shared.kt",
        "kotlin/com/novi/serde/Serializer.kt",
        "csharp/Shared/Shared.cs",
        "csharp/Facet/Runtime/Serde/ISerializer.cs",
        "typescript/Shared.ts",
        "typescript/package.json",
    ]
    .map(|file| dir.path().join(file));
    let contents = r#"{ "name": "Shared" }"#;
    for file in &earlier {
        std::fs::create_dir_all(file.parent().expect("the file has a folder"))
            .expect("should create the folder");
        std::fs::write(file, contents).expect("should write the earlier output");
    }

    let generator = app_with::<Core>();
    let config = |language| Config::builder("Shared", dir.path().join(language)).build();
    for result in [
        generator.swift(&config("swift")),
        generator.kotlin(&config("kotlin")),
        generator.csharp(&config("csharp")),
        generator.typescript(&config("typescript")),
    ] {
        assert!(matches!(result, Err(TypeGenError::Generation(_))));
    }
    let lost: Vec<_> = earlier
        .iter()
        .filter(|file| !std::fs::read_to_string(file).is_ok_and(|text| text == contents))
        .collect();
    assert!(lost.is_empty(), "{lost:?}");
}

/// `FfiBridge` is generated only if `boltffi` is configured, so a type can have
/// that name without it.
#[test]
fn a_type_cannot_be_called_ffi_bridge_with_boltffi() {
    let generator = app_with::<FfiBridge>();
    assert_eq!(name_errors(&generator), vec![]);

    let bridged = generator.boltffi(
        BoltFfi::new()
            .swift("SharedFfi")
            .kotlin()
            .csharp()
            .typescript("shared", PackageLocation::Path("../pkg".to_string())),
    );
    assert_rejected_by(
        &bridged,
        &ALL,
        "has the same name as `FfiBridge`, which `CorePlugin` declares",
    );
}

/// Keeping one and dropping the other silently gave shells a single
/// `Delete` and a compile error far from the cause.
#[test]
fn two_types_cannot_share_a_generated_name() {
    let error = TypeRegistry::new()
        .register_type::<first::Delete>()
        .expect("should register the first type")
        .register_type::<second::Delete>()
        .err()
        .expect("should reject the clashing type");

    let TypeGenError::Generation(message) = error else {
        panic!("expected a generation error");
    };
    assert!(
        message.contains(r#"two types generate as "Delete""#),
        "unexpected message: {message}"
    );
    assert!(
        message.contains("first::Delete"),
        "unexpected message: {message}"
    );
    assert!(
        message.contains("second::Delete"),
        "unexpected message: {message}"
    );
}

/// The clash is just as real when the second type is reached through a
/// field of a registered type.
#[test]
fn a_nested_type_cannot_share_a_generated_name() {
    let error = TypeRegistry::new()
        .register_type::<first::Delete>()
        .expect("should register the first type")
        .register_type::<Holder>()
        .err()
        .expect("should reject the clashing type");

    let TypeGenError::Generation(message) = error else {
        panic!("expected a generation error");
    };
    assert!(
        message.contains(r#"two types generate as "Delete""#),
        "unexpected message: {message}"
    );
    assert!(
        message.contains("first::Delete"),
        "unexpected message: {message}"
    );
    assert!(
        message.contains("second::Delete"),
        "unexpected message: {message}"
    );
}

pub mod feature {
    use crux_core::{Command, macros::effect, render::RenderOperation};
    use facet::Facet;

    use super::{Event, ViewModel};

    #[effect(facet_typegen)]
    #[facet(facet_generate_attrs::namespace = "Feature")]
    pub enum Effect {
        Render(RenderOperation),
    }

    #[derive(Default)]
    pub struct App;

    impl crux_core::App for App {
        type Event = Event;
        type Model = ();
        type ViewModel = ViewModel;
        type Effect = Effect;

        fn update(&self, _event: Event, _model: &mut Self::Model) -> Command<Effect, Event> {
            Command::done()
        }

        fn view(&self, _model: &Self::Model) -> Self::ViewModel {
            ViewModel
        }
    }

    #[allow(clippy::unsafe_derive_deserialize)]
    #[derive(Facet)]
    #[facet(facet_generate_attrs::namespace = "Feature")]
    pub struct Core {
        pub ok: String,
    }

    #[allow(clippy::unsafe_derive_deserialize)]
    #[derive(Facet)]
    #[facet(facet_generate_attrs::namespace = "Feature")]
    pub struct EffectHandler {
        pub whoops: String,
    }
}

pub mod other {
    use facet::Facet;

    #[allow(clippy::unsafe_derive_deserialize)]
    #[derive(Facet)]
    #[facet(facet_generate_attrs::namespace = "Other")]
    pub struct Core {
        pub ok: String,
    }
}

/// The generator for [`feature::App`] and the type `T`.
fn feature_app_with<T: for<'a> Facet<'a>>() -> CodeGenerator {
    TypeRegistry::new()
        .register_app::<feature::App>()
        .expect("should register the app")
        .register_type::<T>()
        .expect("should register the type")
        .build()
        .expect("should build the registry")
}

/// The handler API is in the namespace of the effect, so its names cannot be the
/// name of a type there. In C#, the name is `IEffectHandler`.
#[test]
fn a_handler_name_clashes_in_the_effect_namespace() {
    assert_rejected_by(
        &feature_app_with::<feature::EffectHandler>(),
        &["swift", "kotlin", "typescript"],
        "has the same name as `EffectHandler`, which `EffectHandlerPlugin` declares",
    );
}

/// `Core` is in the namespace of `Request`, which is ROOT, so its name cannot be
/// the name of a type there, also when the effect is in a namespace.
#[test]
fn core_clashes_in_root_when_the_effect_is_in_a_namespace() {
    assert_rejected_by(
        &feature_app_with::<Core>(),
        &ALL,
        "has the same name as `Core`, which `CorePlugin` declares",
    );
}

/// The C# class of the `Dispatch(request)` extension method is in ROOT.
#[test]
fn a_type_cannot_be_called_like_the_csharp_dispatch_extensions() {
    assert_rejected_by(
        &app_with::<EffectDispatcherExtensions>(),
        &["csharp"],
        "has the same name as `EffectDispatcherExtensions`, which `DispatchRequestPlugin` declares",
    );
}

#[test]
fn a_generated_name_is_allowed_outside_its_namespace() {
    let generator = TypeRegistry::new()
        .register_app::<feature::App>()
        .expect("should register the app")
        .register_type::<feature::Core>()
        .expect("should register the effect-namespace type")
        .register_type::<EffectHandler>()
        .expect("should register the root type")
        .register_type::<other::Core>()
        .expect("should register the other-namespace type")
        .build()
        .expect("should build the registry");
    assert_eq!(name_errors(&generator), vec![]);
}
