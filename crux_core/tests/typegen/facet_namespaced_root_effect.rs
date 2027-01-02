// `#[derive(Facet)]` generates `unsafe` methods.
#![allow(clippy::unsafe_derive_deserialize)]

use std::{fs, path::Path};

use crux_core::{
    Command,
    macros::{Operation, effect},
    render::RenderOperation,
    type_generation::facet::{BoltFfi, Config, TypeRegistry},
};
use crux_http::protocol::HttpRequest;
use facet::Facet;
use serde::{Deserialize, Serialize};

use super::toolchain::{build, kotlinc_build, swift_build};

#[derive(Facet)]
#[repr(C)]
#[facet(facet_generate_attrs::namespace = "Feature")]
pub enum Event {
    SignIn,
}

#[derive(Facet)]
#[facet(facet_generate_attrs::namespace = "Feature")]
pub struct ViewModel {
    pub signed_in: bool,
}

/// Ask the shell for the token of the user.
#[derive(Operation, Facet, Debug, Clone, Serialize, Deserialize)]
#[operation(request, output = Token)]
#[facet(facet_generate_attrs::namespace = "Feature")]
pub struct GetToken;

#[derive(Facet, Debug, Clone, Serialize, Deserialize)]
#[facet(facet_generate_attrs::namespace = "Feature")]
pub struct Token {
    pub value: String,
}

#[effect(facet_typegen)]
#[facet(facet_generate_attrs::namespace = "Feature")]
pub enum Effect {
    Render(RenderOperation),
    Http(HttpRequest),
    GetToken(GetToken),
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
        ViewModel { signed_in: false }
    }
}

fn generator() -> crux_core::type_generation::facet::CodeGenerator {
    TypeRegistry::new()
        .register_app::<App>()
        .expect("should register the app")
        .build()
        .expect("should build the registry")
}

pub fn read(path: &Path) -> String {
    fs::read_to_string(path).unwrap_or_else(|e| panic!("should read {}: {e}", path.display()))
}

/// A shell that uses the generated API. It implements the handler from
/// `Feature`, makes a `Core` from ROOT, and calls both entry points of the
/// dispatcher.
const SWIFT_SHELL: &str = r#"import App
import CruxCore
import CruxHttp
import Feature

@available(macOS 10.15, iOS 13.0, tvOS 13.0, watchOS 6.0, *)
struct Handler: Feature.EffectHandler {
    func http(_ operation: CruxHttp.HttpRequest) async -> CruxHttp.HttpResult {
        fatalError("not used")
    }

    func getToken(_ operation: Feature.GetToken) async -> Feature.Token {
        Feature.Token(value: "token")
    }
}

/// A bridge for the function below, which is only compiled, not run.
struct NeverBridge: App.CoreBridge {
    func update(_ event: [UInt8]) -> [UInt8] { [] }
    func resolve(_ id: UInt32, _ output: [UInt8]) -> [UInt8] { [] }
    func view() -> [UInt8] { [] }
}

@available(macOS 14.0, iOS 17.0, tvOS 17.0, watchOS 10.0, *)
@MainActor
func run() {
    let core = App.Core(bridge: NeverBridge(), handler: Handler())
    core.update(Feature.Event.signIn)
    let request = App.Request(id: 0, effect: .getToken(Feature.GetToken()))
    core.process([request])

    let dispatcher = Feature.EffectDispatcher(handler: Handler()) { _, _ in }
    dispatcher.dispatch(request)
    dispatcher.dispatch(request.effect, id: request.id)
}
"#;

/// Adds a `Shell` target with `source` to the generated Swift package.
pub fn add_swift_shell(package: &Path, source: &str) {
    let path = package.join("Package.swift");
    let manifest = read(&path);
    let target = r#"        .target(
            name: "Shell",
            dependencies: ["App", "Feature", "CruxCore", "CruxHttp"]
        ),
"#;
    let with_shell = manifest.replacen("    targets: [\n", &format!("    targets: [\n{target}"), 1);
    assert_ne!(with_shell, manifest, "expected a targets list:\n{manifest}");
    fs::write(&path, with_shell).expect("should write the package manifest");

    let sources = package.join("Sources/Shell");
    fs::create_dir_all(&sources).expect("should create the shell target");
    fs::write(sources.join("Shell.swift"), source).expect("should write the shell");
}

#[test]
fn the_generated_swift_compiles() {
    let dir = tempfile::tempdir().expect("should create a temp dir");
    generator()
        .swift(&Config::builder("App", dir.path()).build())
        .expect("swift type generation should succeed");

    let package = dir.path().join("App");
    let root = read(&package.join("Sources/App/App.swift"));
    let feature = read(&package.join("Sources/Feature/Feature.swift"));
    assert!(root.contains("public final class Core {"), "{root}");
    assert!(root.contains("public protocol CoreBridge"), "{root}");
    assert!(
        root.contains("extension Feature.EffectDispatcher {"),
        "{root}"
    );
    assert!(
        feature.contains("public func dispatch(_ effect: Effect, id: UInt32) {"),
        "{feature}"
    );
    assert!(!feature.contains("class Core"), "{feature}");

    add_swift_shell(&package, SWIFT_SHELL);
    swift_build(&package);
}

#[test]
fn the_generated_kotlin_compiles() {
    let dir = tempfile::tempdir().expect("should create a temp dir");
    generator()
        .kotlin(&Config::builder("com.example.shared", dir.path()).build())
        .expect("kotlin type generation should succeed");

    kotlinc_build(dir.path());
}

#[test]
fn the_generated_csharp_compiles() {
    let dir = tempfile::tempdir().expect("should create a temp dir");
    generator()
        .csharp(&Config::builder("Example.Shared", dir.path()).build())
        .expect("c# type generation should succeed");

    build(
        "dotnet",
        &["build", "--nologo"].map(std::ffi::OsStr::new),
        dir.path(),
    );
}

/// `FfiBridge` and `Core` are in ROOT, and the handler that `Core` takes is in
/// the namespace of the effect. `CoreFfi` stands for the class that `BoltFFI`
/// generates.
#[test]
fn the_generated_csharp_compiles_with_boltffi() {
    let dir = tempfile::tempdir().expect("should create a temp dir");
    generator()
        .boltffi(BoltFfi::new().csharp())
        .csharp(&Config::builder("Example.Shared", dir.path()).build())
        .expect("c# type generation should succeed");
    fs::write(
        dir.path().join("CoreFfi.cs"),
        "namespace Example.Shared;\n\n\
         public sealed class CoreFfi : System.IDisposable\n{\n    \
         public byte[] Update(byte[] data) => data;\n    \
         public byte[] Resolve(uint id, byte[] data) => data;\n    \
         public byte[] View() => [];\n    \
         public void Dispose() { }\n}\n\n\
         public static class Shell\n{\n    \
         public static Core Start(Example.Shared.Feature.IEffectHandler handler) => new(handler);\n}\n",
    )
    .expect("should write the bindings");

    build(
        "dotnet",
        &["build", "--nologo"].map(std::ffi::OsStr::new),
        dir.path(),
    );
}

/// `typescript()` fails unless `tsc` accepts the package.
#[test]
fn the_generated_typescript_type_checks() {
    let dir = tempfile::tempdir().expect("should create a temp dir");
    generator()
        .typescript(&Config::builder("shared_types", dir.path()).build())
        .expect("tsc should type-check the generated package");
}

/// Types named like `Feature`, the Swift module of the effect. In
/// Swift, ROOT refers to the effect as `Feature.Effect`, and the plugins
/// write `Feature.EffectHandler` and `Feature.EffectDispatcher` there. A
/// type `Feature` would capture these names.
mod clash {
    use facet::Facet;

    #[derive(Facet)]
    #[facet(facet_generate_attrs::namespace = "Feature")]
    pub struct Feature {
        pub name: String,
    }

    pub mod root {
        use facet::Facet;

        #[derive(Facet)]
        pub struct Feature {
            pub name: String,
        }
    }
}

/// facet-generate rejects a type named like the Swift module of the
/// effect, in the namespace of the effect and in ROOT. Thus the qualified
/// names that the plugins write in ROOT cannot be captured.
#[test]
fn a_type_named_like_the_swift_module_of_the_effect_is_rejected() {
    let mut in_feature = TypeRegistry::new();
    in_feature
        .register_app::<App>()
        .expect("should register the app")
        .register_type::<clash::Feature>()
        .expect("should register the type");
    let mut in_root = TypeRegistry::new();
    in_root
        .register_app::<App>()
        .expect("should register the app")
        .register_type::<clash::root::Feature>()
        .expect("should register the type");

    for (mut registry, namespace) in [
        (in_feature, r#"in namespace "Feature""#),
        (in_root, "in the root namespace"),
    ] {
        let dir = tempfile::tempdir().expect("should create a temp dir");
        let Err(error) = registry
            .build()
            .expect("should build the registry")
            .swift(&Config::builder("App", dir.path()).build())
        else {
            panic!("expected Swift to reject the type `Feature` {namespace}");
        };
        let message = error.to_string();
        assert!(
            message.contains(&format!("the same as type `Feature` {namespace}")),
            "unexpected error: {message}"
        );
    }
}
