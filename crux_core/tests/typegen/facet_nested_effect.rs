// `#[derive(Facet)]` generates `unsafe` methods.
#![allow(clippy::unsafe_derive_deserialize)]

use crux_core::{
    Command,
    macros::effect,
    render::RenderOperation,
    type_generation::facet::{Config, TypeRegistry},
};
use crux_http::protocol::HttpRequest;
use facet::Facet;

use super::toolchain::swift_build;

/// Adds a `Shell` target to the generated Swift package at `package`, with
/// `source` as its only file. The target depends on the host module
/// (`App`) and on the `Account` module, as a real shell does. Names that
/// both modules declare (for example `EffectHandler`) are then ambiguous
/// in `source`, unless it qualifies them.
fn add_shell_target(package: &std::path::Path, source: &str) {
    let path = package.join("Package.swift");
    let manifest = std::fs::read_to_string(&path).expect("should write a package manifest");
    let target = r#"        .target(
            name: "Shell",
            dependencies: ["App", "Account", "CruxCore", "CruxHttp"]
        ),
"#;
    let with_shell = manifest.replacen("    targets: [\n", &format!("    targets: [\n{target}"), 1);
    assert_ne!(with_shell, manifest, "expected a targets list:\n{manifest}");
    std::fs::write(&path, with_shell).expect("should write the package manifest");

    let sources = package.join("Sources/Shell");
    std::fs::create_dir_all(&sources).expect("should create the shell target");
    std::fs::write(sources.join("ShellUsage.swift"), source).expect("should write the shell usage");
}

/// Reads the Swift module of the host.
fn swift_source() -> String {
    let dir = tempfile::tempdir().expect("should create a temp dir");
    generator()
        .swift(&Config::builder("App", dir.path()).build())
        .expect("swift type generation should succeed");
    std::fs::read_to_string(dir.path().join("App/Sources/App/App.swift"))
        .expect("should write a Swift module")
}

/// The packaged app, in the `Account` namespace. It is a full `App`, so it
/// can run standalone with its own `Core`, or nested in a host.
mod account {
    #![allow(clippy::unsafe_derive_deserialize)]

    use crux_core::{
        Command,
        macros::{Operation, effect},
        render::RenderOperation,
    };
    use crux_http::protocol::HttpRequest;
    use facet::Facet;
    use serde::{Deserialize, Serialize};

    /// Ask the shell for an access token.
    ///
    /// It has no namespace of its own, so the child's `Export` puts it in
    /// the namespace of the child effect.
    #[derive(Operation, Facet, Debug, Clone, Serialize, Deserialize)]
    #[operation(request, output = String)]
    pub struct GetToken;

    #[effect(facet_typegen)]
    #[facet(facet_generate_attrs::namespace = "Account")]
    pub enum Effect {
        Http(HttpRequest),
        GetToken(GetToken),
        Render(RenderOperation),
    }

    #[derive(Facet)]
    #[repr(C)]
    #[facet(facet_generate_attrs::namespace = "Account")]
    pub enum Event {
        SignIn,
    }

    #[derive(Facet)]
    #[facet(facet_generate_attrs::namespace = "Account")]
    pub struct ViewModel {
        pub signed_in: bool,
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
}

#[derive(Facet)]
#[repr(C)]
#[allow(dead_code)]
pub enum Event {
    Account(account::Event),
}

/// The host's view model holds the view model of the child.
#[derive(Facet)]
pub struct ViewModel {
    pub account: account::ViewModel,
}

#[effect(facet_typegen)]
pub enum Effect {
    Render(RenderOperation),
    Http(HttpRequest),
    /// Sign the user in, and manage the account.
    #[effect(nested)]
    Account(account::Effect),
}

/// The host holds the child app, and gives its events and its view to
/// the child.
#[derive(Default)]
pub struct App {
    account: account::App,
}

impl crux_core::App for App {
    type Event = Event;
    type Model = ();
    type ViewModel = ViewModel;
    type Effect = Effect;

    fn update(&self, event: Event, model: &mut Self::Model) -> Command<Effect, Event> {
        match event {
            Event::Account(event) => self
                .account
                .update(event, model)
                .map_event(Event::Account)
                .map_effect(Effect::Account),
        }
    }

    fn view(&self, model: &Self::Model) -> Self::ViewModel {
        ViewModel {
            account: self.account.view(model),
        }
    }
}

fn generator() -> crux_core::type_generation::facet::CodeGenerator {
    TypeRegistry::new()
        .register_app::<App>()
        .expect("should register the host app")
        .build()
        .expect("should build the registry")
}

/// The registry holds the effect of the app and the effects that it
/// nests. An effect that the app does not nest is a second app's effect,
/// which the registry rejects.
#[test]
fn an_effect_that_is_not_nested_is_rejected() {
    let mut registry = TypeRegistry::new();
    registry
        .register_app::<App>()
        .expect("should register the host app");
    <super::facet_clash_test::feature::Effect as crux_core::type_generation::facet::Export>::register_types(&mut registry)
            .expect("should register the second effect");

    let Err(error) = registry.build() else {
        panic!("expected the registry to reject an effect that is not nested");
    };
    let message = error.to_string();
    assert!(
        message.contains("a TypeRegistry holds one effect"),
        "unexpected error: {message}"
    );
    assert!(
        message.contains("`ROOT::Effect` and `Feature::Effect`"),
        "unexpected error: {message}"
    );
}

#[test]
fn the_host_effect_is_primary() {
    let generator = generator();
    let effects = generator.effects();
    assert_eq!(effects.len(), 2);
    assert_eq!(effects[0].effect.name, "Effect");
    assert_eq!(effects[0].effect.namespace.to_string(), "ROOT");
    assert_eq!(effects[1].effect.name, "Effect");
    assert_eq!(
        effects[0].variants[2]
            .nested
            .as_ref()
            .map(|name| name.namespace.to_string()),
        Some("Account".to_string())
    );
}

/// `Core` treats the render of the child, which crosses the FFI as
/// `Account(Render)`, as a render: it re-reads the view and does not
/// dispatch the request.
#[test]
fn core_handles_the_nested_render() {
    let source = swift_source();
    let process = source
        .split("public func process(_ requests: [Request]) {")
        .nth(1)
        .expect("Core should have process(_ requests:)");
    let expected = "\
        for request in requests {
            switch request.effect {
            case .render, .account(.render):
                view = try! ViewModel.bincodeDeserialize(input: bridge.view())
                continue
            default:
                break
            }
            dispatcher.dispatch(request)
        }";
    assert!(
        process.trim_start().starts_with(expected.trim_start()),
        "unexpected request processing in Core:\n{process}"
    );
}

#[test]
fn the_generated_swift_compiles() {
    let dir = tempfile::tempdir().expect("should create a temp dir");
    generator()
        .swift(&Config::builder("App", dir.path()).build())
        .expect("swift type generation should succeed");

    let package = dir.path().join("App");
    // A shell's handlers, in a module of their own that imports both the
    // host module and `Account`. This checks that a Swift type can
    // conform to both protocols called `EffectHandler`, and that the host
    // dispatcher takes a request of the child. `Core.process` takes a
    // nested render.
    add_shell_target(&package, SHELL_USAGE);
    swift_build(&package);
}

/// The nested variant's doc comment goes on the `account` member of the
/// host's `EffectHandler`.
#[test]
fn the_handler_member_carries_the_variant_doc() {
    let source = swift_source();
    assert!(
            source.contains(
                "    /// Sign the user in, and manage the account.\n    var account: any Account.EffectHandler { get }"
            ),
            "expected the variant's doc on the handler member:\n{source}"
        );
}

/// The child's namespace does not claim `Core`, `CoreBridge` or
/// `FfiBridge`, because only the namespace of the root effect gets them.
#[test]
fn core_names_are_free_in_the_child_namespace() {
    #[derive(Facet)]
    #[facet(facet_generate_attrs::namespace = "Account")]
    struct Core;

    TypeRegistry::new()
        .register_app::<App>()
        .expect("should register the host app")
        .register_type::<Core>()
        .expect("should register the type")
        .build()
        .expect("`Core` should be free in the child namespace");
}

/// The child's namespace still claims the handler API, because Swift
/// emits one for each effect.
#[test]
fn handler_names_are_reserved_in_the_child_namespace() {
    #[derive(Facet)]
    #[facet(facet_generate_attrs::namespace = "Account")]
    struct EffectHandler;

    let Err(error) = TypeRegistry::new()
        .register_app::<App>()
        .expect("should register the host app")
        .register_type::<EffectHandler>()
        .expect("should register the type")
        .build()
    else {
        panic!("expected `EffectHandler` to be reserved in the child namespace");
    };
    assert!(
        error
            .to_string()
            .contains("`EffectHandler` is generated for the shell API"),
        "unexpected error: {error}"
    );
}

/// The child app registered as the root app, as a shell that runs it
/// standalone does. Its types keep the `Account` namespace.
fn standalone_generator() -> crux_core::type_generation::facet::CodeGenerator {
    TypeRegistry::new()
        .register_app::<account::App>()
        .expect("should register the child app")
        .build()
        .expect("should build the registry")
}

/// Generates the Swift package of the child app, registered standalone.
fn standalone_swift(dir: &std::path::Path) -> std::path::PathBuf {
    standalone_generator()
        .swift(&Config::builder("App", dir).build())
        .expect("swift type generation should succeed");
    dir.join("App")
}

/// The child app, registered standalone, keeps its types in `Account`.
/// `Request` and `Requests` are in ROOT and refer to `Account.Effect`.
/// The `Account` target does not depend on ROOT, so the package has no
/// cycle.
#[test]
fn the_standalone_child_keeps_its_namespace() {
    let dir = tempfile::tempdir().expect("should create a temp dir");
    let package = standalone_swift(dir.path());

    let root = std::fs::read_to_string(package.join("Sources/App/App.swift"))
        .expect("should write the ROOT module");
    assert!(root.contains("public struct Request: Hashable, Equatable {"));
    assert!(root.contains("public var effect: Account.Effect"));
    assert!(root.contains("public struct Requests: Hashable, Equatable {"));

    let manifest = std::fs::read_to_string(package.join("Package.swift"))
        .expect("should write a package manifest");
    assert!(
        manifest.contains(
            r#"name: "Account",
            dependencies: ["CruxCore", "CruxHttp", "Serde"]"#
        ),
        "expected the Account target not to depend on ROOT:\n{manifest}"
    );
}

/// The child app, registered standalone, compiles in Swift. `Core` and
/// `dispatch(_ request: Request)` are in ROOT, beside `Request`, and the
/// handler API is in `Account`, beside the effect.
#[test]
fn the_standalone_swift_compiles() {
    let dir = tempfile::tempdir().expect("should create a temp dir");
    let package = standalone_swift(dir.path());
    add_shell_target(&package, STANDALONE_SHELL_USAGE);
    swift_build(&package);
}

/// Kotlin, TypeScript and C# do not support a nested effect yet. Their
/// plugins would treat the nested variant as an operation and generate a
/// wrong API, so the generator rejects it with an error.
#[test]
fn other_languages_reject_a_nested_effect() {
    let generator = generator();

    for (language, result) in [
        (
            "Kotlin",
            generator.kotlin(&Config::builder("app", tempfile::tempdir().unwrap().path()).build()),
        ),
        (
            "C#",
            generator.csharp(&Config::builder("app", tempfile::tempdir().unwrap().path()).build()),
        ),
        (
            "TypeScript",
            generator
                .typescript(&Config::builder("app", tempfile::tempdir().unwrap().path()).build()),
        ),
    ] {
        let Err(error) = result else {
            panic!("expected {language} to reject the nested effect");
        };
        assert_eq!(
            error.to_string(),
            format!(
                "type generation failed: nested effects are not supported in {language} yet: variant `Account` of effect `Effect` is marked `#[effect(nested)]`"
            ),
        );
    }
}

/// A shell that runs the child app standalone, with the handler that a
/// host shell also uses.
const STANDALONE_SHELL_USAGE: &str = r#"import Account
import App
import CruxCore
import CruxHttp

@available(macOS 10.15, iOS 13.0, tvOS 13.0, watchOS 6.0, *)
struct AccountHandler: Account.EffectHandler {
    func http(_ operation: CruxHttp.HttpRequest) async -> CruxHttp.HttpResult {
        fatalError("not used")
    }

    func getToken(_ operation: Account.GetToken) async -> String {
        "token"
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
func runTheChildStandalone() {
    let core = App.Core(bridge: NeverBridge(), handler: AccountHandler())
    core.update(Account.Event.signIn)
    core.process([App.Request(id: 0, effect: .getToken(Account.GetToken()))])
}
"#;

/// A host shell. It imports both modules, so it qualifies the names that
/// both declare: `EffectHandler`, `EffectDispatcher`, `EffectSink`,
/// `OperationKind` and `Effect`.
const SHELL_USAGE: &str = r#"import Account
import App
import CruxCore
import CruxHttp

@available(macOS 10.15, iOS 13.0, tvOS 13.0, watchOS 6.0, *)
struct AccountHandler: Account.EffectHandler {
    func http(_ operation: CruxHttp.HttpRequest) async -> CruxHttp.HttpResult {
        fatalError("not used")
    }

    func getToken(_ operation: Account.GetToken) async -> String {
        "token"
    }
}

@available(macOS 10.15, iOS 13.0, tvOS 13.0, watchOS 6.0, *)
struct HostHandler: App.EffectHandler {
    let account: any Account.EffectHandler = AccountHandler()

    func http(_ operation: CruxHttp.HttpRequest) async -> CruxHttp.HttpResult {
        fatalError("not used")
    }
}

@available(macOS 10.15, iOS 13.0, tvOS 13.0, watchOS 6.0, *)
func dispatchAChildRequest() {
    let dispatcher = App.EffectDispatcher(handler: HostHandler()) { _, _ in }
    dispatcher.dispatch(App.Request(id: 1, effect: .account(.getToken(Account.GetToken()))))
    let kind: App.OperationKind? = App.Effect.account(.getToken(Account.GetToken())).operationKind
    _ = kind
}

/// A bridge for the function below, which is only compiled, not run.
struct NeverBridge: App.CoreBridge {
    func update(_ event: [UInt8]) -> [UInt8] { [] }
    func resolve(_ id: UInt32, _ output: [UInt8]) -> [UInt8] { [] }
    func view() -> [UInt8] { [] }
}

@available(macOS 14.0, iOS 17.0, tvOS 17.0, watchOS 10.0, *)
@MainActor
func processANestedRender() {
    let core = App.Core(bridge: NeverBridge(), handler: HostHandler())
    core.process([App.Request(id: 0, effect: .account(.render(CruxCore.RenderOperation())))])
}
"#;
