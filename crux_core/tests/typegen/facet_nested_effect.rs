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
    add_target(package, source, &["App", "Account", "CruxCore", "CruxHttp"]);
}

/// Adds a `Shell` target to the generated Swift package at `package`, with
/// `source` as its only file and `dependencies` as its dependencies.
fn add_target(package: &std::path::Path, source: &str, dependencies: &[&str]) {
    let path = package.join("Package.swift");
    let manifest = std::fs::read_to_string(&path).expect("should write a package manifest");
    let dependencies = dependencies
        .iter()
        .map(|dependency| format!("\"{dependency}\""))
        .collect::<Vec<_>>()
        .join(", ");
    let target = format!(
        r#"        .target(
            name: "Shell",
            dependencies: [{dependencies}]
        ),
"#
    );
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

/// The packaged app. It is a full `App` with no namespace attributes, so it
/// can run standalone with its own `Core`, or nested in a host. The host puts
/// its types in the `Account` namespace.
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
    pub enum Effect {
        Http(HttpRequest),
        GetToken(GetToken),
        Render(RenderOperation),
    }

    #[derive(Facet)]
    #[repr(C)]
    pub enum Event {
        SignIn,
    }

    #[derive(Facet)]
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
    #[effect(nested(app = account::App))]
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

/// The registry name of each registered type, as `namespace::name`.
pub fn registered(generator: crux_core::type_generation::facet::CodeGenerator) -> Vec<String> {
    generator
        .registry()
        .keys()
        .map(ToString::to_string)
        .collect()
}

/// `nested(app = account::App)` puts the effect, the `Event`, the
/// `ViewModel` and the operations of the child in the namespace `Account`,
/// which is the name of the variant. The child declares no namespace itself.
#[test]
fn the_child_types_are_in_the_namespace_of_the_variant() {
    let names = registered(generator());
    for name in [
        "Account::Effect",
        "Account::Event",
        "Account::ViewModel",
        "Account::GetToken",
        "ROOT::Effect",
        "ROOT::Event",
        "ROOT::ViewModel",
    ] {
        assert!(
            names.iter().any(|n| n == name),
            "expected {name} in {names:?}"
        );
    }
}

/// A host that gives the child the namespace `Auth`, not the name of the
/// variant.
mod auth_host {
    #![allow(clippy::unsafe_derive_deserialize)]

    use crux_core::{Command, macros::effect, render::RenderOperation};
    use facet::Facet;

    use super::account;

    #[derive(Facet)]
    #[repr(C)]
    #[allow(dead_code)]
    pub enum Event {
        Account(account::Event),
    }

    #[derive(Facet)]
    pub struct ViewModel {
        pub account: account::ViewModel,
    }

    #[effect(facet_typegen)]
    pub enum Effect {
        Render(RenderOperation),
        #[effect(nested(app = account::App, namespace = "Auth"))]
        Account(account::Effect),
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
            ViewModel {
                account: account::ViewModel { signed_in: false },
            }
        }
    }
}

/// `namespace = "Auth"` overrides the name of the variant.
#[test]
fn the_namespace_argument_overrides_the_variant_name() {
    let generator = TypeRegistry::new()
        .register_app::<auth_host::App>()
        .expect("should register the host app")
        .build()
        .expect("should build the registry");
    let names = registered(generator);
    for name in [
        "Auth::Effect",
        "Auth::Event",
        "Auth::ViewModel",
        "Auth::GetToken",
    ] {
        assert!(
            names.iter().any(|n| n == name),
            "expected {name} in {names:?}"
        );
    }
    assert!(
        !names.iter().any(|n| n.starts_with("Account::")),
        "expected no types in Account: {names:?}"
    );
}

/// A child that puts its own types in the namespace `Profile`. A host must
/// give it the same namespace.
mod annotated {
    #![allow(clippy::unsafe_derive_deserialize)]

    use crux_core::{
        Command,
        macros::{Operation, effect},
        render::RenderOperation,
    };
    use facet::Facet;
    use serde::{Deserialize, Serialize};

    /// Ask the shell for the name of the user.
    #[derive(Operation, Facet, Debug, Clone, Serialize, Deserialize)]
    #[operation(request, output = String)]
    pub struct GetName;

    #[effect(facet_typegen)]
    #[facet(facet_generate_attrs::namespace = "Profile")]
    pub enum Effect {
        GetName(GetName),
        Render(RenderOperation),
    }

    #[derive(Facet)]
    #[repr(C)]
    #[facet(facet_generate_attrs::namespace = "Profile")]
    pub enum Event {
        Load,
    }

    #[derive(Facet)]
    #[facet(facet_generate_attrs::namespace = "Profile")]
    pub struct ViewModel {
        pub name: String,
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
            ViewModel {
                name: String::new(),
            }
        }
    }

    /// Defines a host module `$name` that nests the annotated child in the
    /// variant `User`, with the arguments `$nested` of `#[effect(...)]`.
    macro_rules! host {
        ($name:ident, $($nested:tt)*) => {
            pub mod $name {
                #![allow(clippy::unsafe_derive_deserialize)]

                use crux_core::{Command, macros::effect, render::RenderOperation};
                use facet::Facet;

                #[derive(Facet)]
                #[repr(C)]
                #[allow(dead_code)]
                pub enum Event {
                    User(super::Event),
                }

                #[derive(Facet)]
                pub struct ViewModel {
                    pub user: super::ViewModel,
                }

                #[effect(facet_typegen)]
                pub enum Effect {
                    Render(RenderOperation),
                    #[effect($($nested)*)]
                    User(super::Effect),
                }

                #[derive(Default)]
                pub struct App;

                impl crux_core::App for App {
                    type Event = Event;
                    type Model = ();
                    type ViewModel = ViewModel;
                    type Effect = Effect;

                    fn update(
                        &self,
                        _event: Event,
                        _model: &mut Self::Model,
                    ) -> Command<Effect, Event> {
                        Command::done()
                    }

                    fn view(&self, _model: &Self::Model) -> Self::ViewModel {
                        ViewModel {
                            user: super::ViewModel {
                                name: String::new(),
                            },
                        }
                    }
                }
            }
        };
    }

    // The host gives the namespace of the child's own attribute.
    host!(agreeing, nested(app = super::App, namespace = "Profile"));
    // The host gives `User`, the name of the variant.
    host!(disagreeing, nested(app = super::App));
}

/// A child with its own `fg::namespace` can be nested if the host gives the
/// same namespace.
#[test]
fn a_child_with_its_own_namespace_is_accepted_in_that_namespace() {
    let generator = TypeRegistry::new()
        .register_app::<annotated::agreeing::App>()
        .expect("should register the host app")
        .build()
        .expect("should build the registry");
    assert_eq!(
        generator.effects()[0].variants[1]
            .nested
            .as_ref()
            .map(|name| name.namespace.to_string()),
        Some("Profile".to_string())
    );
    let names = registered(generator);
    for name in [
        "Profile::Effect",
        "Profile::Event",
        "Profile::ViewModel",
        "Profile::GetName",
    ] {
        assert!(
            names.iter().any(|n| n == name),
            "expected {name} in {names:?}"
        );
    }
}

/// A child with its own `fg::namespace` in a host that gives a different
/// namespace is an error. The message tells the user what to change.
#[test]
fn a_child_with_a_different_namespace_is_rejected() {
    let Err(error) = TypeRegistry::new().register_app::<annotated::disagreeing::App>() else {
        panic!("expected the registry to reject `Profile` in `User`");
    };
    let message = error.to_string();
    assert!(
        message.contains(
            "`typegen::facet_nested_effect::annotated::Effect` has its own namespace `Profile`, \
             but the host puts it in the namespace `User`. \
             Use `#[effect(nested(namespace = \"Profile\"))]` on the host, \
             or remove the `fg::namespace` attribute from the type. Cause: "
        ),
        "unexpected error: {message}"
    );
    assert!(
        message.contains(r#"in two namespaces, "Profile" and "User""#),
        "unexpected error: {message}"
    );
}

/// A host with a bare `#[effect(nested)]`. The macro pins only the FFI enum
/// of the child effect, so the host puts the child's `Event` and `ViewModel`
/// in the namespace with field-level attributes.
mod bare_host {
    #![allow(clippy::unsafe_derive_deserialize)]

    use crux_core::{Command, macros::effect, render::RenderOperation};
    use facet::Facet;

    use super::account;

    #[derive(Facet)]
    #[repr(C)]
    #[allow(dead_code)]
    pub enum Event {
        Account(#[facet(facet_generate_attrs::namespace = "Account")] account::Event),
    }

    #[derive(Facet)]
    pub struct ViewModel {
        #[facet(facet_generate_attrs::namespace = "Account")]
        pub account: account::ViewModel,
    }

    #[effect(facet_typegen)]
    pub enum Effect {
        Render(RenderOperation),
        #[effect(nested)]
        Account(account::Effect),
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
            ViewModel {
                account: account::ViewModel { signed_in: false },
            }
        }
    }
}

/// With a bare `#[effect(nested)]`, the child effect is in the namespace of
/// the variant, and the field-level attributes of the host put the `Event`
/// and the `ViewModel` of the child there too.
#[test]
fn a_bare_nested_variant_pins_only_the_effect() {
    let generator = TypeRegistry::new()
        .register_app::<bare_host::App>()
        .expect("should register the host app")
        .build()
        .expect("should build the registry");
    let names = registered(generator);
    for name in [
        "Account::Effect",
        "Account::Event",
        "Account::ViewModel",
        "Account::GetToken",
    ] {
        assert!(
            names.iter().any(|n| n == name),
            "expected {name} in {names:?}"
        );
    }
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
/// standalone does. No host gives it a namespace, so its types are in ROOT,
/// as the types of any app are.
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

/// The child app, registered standalone, has its types in ROOT, beside
/// `Request` and `Requests`. The package has no `Account` target.
#[test]
fn the_standalone_child_is_in_root() {
    let generator = standalone_generator();
    let effects = generator.effects();
    assert_eq!(effects.len(), 1);
    assert_eq!(effects[0].effect.namespace.to_string(), "ROOT");

    let dir = tempfile::tempdir().expect("should create a temp dir");
    let package = standalone_swift(dir.path());

    let root = std::fs::read_to_string(package.join("Sources/App/App.swift"))
        .expect("should write the ROOT module");
    assert!(root.contains("public struct Request: Hashable, Equatable {"));
    assert!(root.contains("public var effect: Effect"));
    assert!(root.contains("public struct Requests: Hashable, Equatable {"));
    assert!(root.contains("public enum Event: Hashable, Equatable {"));
    assert!(root.contains("public struct ViewModel: Hashable, Equatable {"));
    assert!(root.contains("public struct GetToken: Hashable, Equatable {"));

    assert!(
        !package.join("Sources/Account").exists(),
        "expected no Account target"
    );
}

/// The child app, registered standalone, compiles in Swift. `Core`, the
/// handler API and the types of the app are all in ROOT.
#[test]
fn the_standalone_swift_compiles() {
    let dir = tempfile::tempdir().expect("should create a temp dir");
    let package = standalone_swift(dir.path());
    add_target(
        &package,
        STANDALONE_SHELL_USAGE,
        &["App", "CruxCore", "CruxHttp"],
    );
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

/// A shell that runs the child app standalone. The types of the app are in
/// the `App` module.
const STANDALONE_SHELL_USAGE: &str = r#"import App
import CruxCore
import CruxHttp

@available(macOS 10.15, iOS 13.0, tvOS 13.0, watchOS 6.0, *)
struct AccountHandler: App.EffectHandler {
    func http(_ operation: CruxHttp.HttpRequest) async -> CruxHttp.HttpResult {
        fatalError("not used")
    }

    func getToken(_ operation: App.GetToken) async -> String {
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
    core.update(App.Event.signIn)
    core.process([App.Request(id: 0, effect: .getToken(App.GetToken()))])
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

/// A host and a child that both use `Shared`, which has no namespace.
mod shared_type {
    #![allow(clippy::unsafe_derive_deserialize)]

    use facet::Facet;

    #[derive(Facet)]
    pub struct Shared {
        pub id: u32,
    }

    pub mod child {
        use crux_core::{Command, macros::effect, render::RenderOperation};
        use facet::Facet;

        #[effect(facet_typegen)]
        pub enum Effect {
            Render(RenderOperation),
        }

        #[derive(Facet)]
        #[repr(C)]
        #[allow(dead_code)]
        pub enum Event {
            Select(super::Shared),
        }

        #[derive(Facet)]
        pub struct ViewModel;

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
    }

    pub mod host {
        use crux_core::{Command, macros::effect, render::RenderOperation};
        use facet::Facet;

        #[derive(Facet)]
        #[repr(C)]
        #[allow(dead_code)]
        pub enum Event {
            Child(super::child::Event),
            Select(super::Shared),
        }

        #[derive(Facet)]
        pub struct ViewModel {
            pub child: super::child::ViewModel,
        }

        #[effect(facet_typegen)]
        pub enum Effect {
            Render(RenderOperation),
            #[effect(nested(app = super::child::App))]
            Child(super::child::Effect),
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
                ViewModel {
                    child: super::child::ViewModel,
                }
            }
        }
    }
}

/// A type with no namespace that both the host and the child use is reached
/// in two namespaces, which is an error. Give the type a namespace of its own
/// to fix it.
#[test]
fn a_type_that_the_host_and_the_child_share_is_an_error() {
    let Err(error) = TypeRegistry::new().register_app::<shared_type::host::App>() else {
        panic!("expected `Shared` to be in two namespaces");
    };
    assert!(
        error.to_string().contains(
            r#"`typegen::facet_nested_effect::shared_type::Shared` is in two namespaces, `ROOT` and `Child`, because types in both refer to it. Give it a namespace of its own with `#[facet(fg::namespace = "...")]`. A type that both a nested app and its host use needs a namespace of its own. Cause: "#
        ),
        "unexpected error: {error}"
    );
    assert!(
        error.to_string().contains(
            r#"generates as "Shared" in two namespaces, "ROOT" and "Child". A type can be in only one namespace."#
        ),
        "unexpected error: {error}"
    );
}

/// A child app whose `ViewModel` is `()`, nested with `app = ...`.
mod unit_view_model {
    use crux_core::{Command, macros::effect, render::RenderOperation};
    use facet::Facet;

    pub mod child {
        use crux_core::{Command, macros::effect, render::RenderOperation};
        use facet::Facet;

        #[effect(facet_typegen)]
        pub enum Effect {
            Render(RenderOperation),
        }

        #[derive(Facet)]
        #[repr(C)]
        pub enum Event {
            Start,
        }

        #[derive(Default)]
        pub struct App;

        impl crux_core::App for App {
            type Event = Event;
            type Model = ();
            type ViewModel = ();
            type Effect = Effect;

            fn update(&self, _event: Event, _model: &mut Self::Model) -> Command<Effect, Event> {
                Command::done()
            }

            fn view(&self, _model: &Self::Model) {}
        }
    }

    #[derive(Facet)]
    #[repr(C)]
    #[allow(dead_code)]
    pub enum Event {
        Child(child::Event),
    }

    #[derive(Facet)]
    pub struct ViewModel;

    #[effect(facet_typegen)]
    pub enum Effect {
        Render(RenderOperation),
        #[effect(nested(app = child::App))]
        Child(child::Effect),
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
}

/// A child app whose `ViewModel` is `()` can be nested with `app = ...`.
/// The `ViewModel` has nothing to put in a namespace, so the macro doesn't pin
/// it. The `Event` and the effect of the child are in its namespace.
#[test]
fn a_view_model_with_nothing_to_pin_is_accepted() {
    let names = registered(
        TypeRegistry::new()
            .register_app::<unit_view_model::App>()
            .expect("should register the host app")
            .build()
            .expect("should build the registry"),
    );
    for name in ["Child::Effect", "Child::Event"] {
        assert!(
            names.iter().any(|n| n == name),
            "expected {name} in {names:?}"
        );
    }
}

/// A child app whose `ViewModel` is a list of `Item`. The host holds it in a
/// field with no attribute.
mod list_view_model {
    use crux_core::{Command, macros::effect, render::RenderOperation};
    use facet::Facet;

    pub mod items {
        use crux_core::{Command, macros::effect, render::RenderOperation};
        use facet::Facet;

        #[derive(Facet)]
        pub struct Item {
            pub name: String,
        }

        #[effect(facet_typegen)]
        pub enum Effect {
            Render(RenderOperation),
        }

        #[derive(Facet)]
        #[repr(C)]
        pub enum Event {
            Refresh,
        }

        #[derive(Default)]
        pub struct App;

        impl crux_core::App for App {
            type Event = Event;
            type Model = ();
            type ViewModel = Vec<Item>;
            type Effect = Effect;

            fn update(&self, _event: Event, _model: &mut Self::Model) -> Command<Effect, Event> {
                Command::done()
            }

            fn view(&self, _model: &Self::Model) -> Self::ViewModel {
                Vec::new()
            }
        }
    }

    #[derive(Facet)]
    #[repr(C)]
    #[allow(dead_code)]
    pub enum Event {
        Items(items::Event),
    }

    #[derive(Facet)]
    pub struct ViewModel {
        pub items: Vec<items::Item>,
    }

    #[effect(facet_typegen)]
    pub enum Effect {
        Render(RenderOperation),
        #[effect(nested(app = items::App))]
        Items(items::Effect),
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
            ViewModel { items: Vec::new() }
        }
    }
}

fn list_view_model_generator() -> crux_core::type_generation::facet::CodeGenerator {
    TypeRegistry::new()
        .register_app::<list_view_model::App>()
        .expect("should register the host app")
        .build()
        .expect("should build the registry")
}

/// The pin of a `ViewModel` of `Vec<Item>` goes to `Item`. So `Item` is in
/// the namespace of the child, also from the host's field with no attribute.
#[test]
fn a_view_model_that_is_a_list_pins_its_items() {
    let names = registered(list_view_model_generator());
    for name in ["Items::Effect", "Items::Event", "Items::Item"] {
        assert!(
            names.iter().any(|n| n == name),
            "expected {name} in {names:?}"
        );
    }
    assert!(
        !names.iter().any(|n| n == "ROOT::Item"),
        "expected no ROOT::Item in {names:?}"
    );
}

#[test]
fn a_view_model_that_is_a_list_compiles_in_swift() {
    let dir = tempfile::tempdir().expect("should create a temp dir");
    list_view_model_generator()
        .swift(&Config::builder("App", dir.path()).build())
        .expect("swift type generation should succeed");
    swift_build(&dir.path().join("App"));
}

/// Two children whose `ViewModel` types hold one `Shared` struct, through
/// different collections.
mod shared_through_collections {
    use crux_core::{Command, macros::effect, render::RenderOperation};
    use facet::Facet;

    #[derive(Facet)]
    pub struct Shared {
        pub id: u32,
    }

    macro_rules! child {
        ($name:ident, $view_model:ty) => {
            pub mod $name {
                use crux_core::{Command, macros::effect, render::RenderOperation};
                use facet::Facet;

                #[effect(facet_typegen)]
                pub enum Effect {
                    Render(RenderOperation),
                }

                #[derive(Facet)]
                #[repr(C)]
                pub enum Event {
                    Start,
                }

                #[derive(Default)]
                pub struct App;

                impl crux_core::App for App {
                    type Event = Event;
                    type Model = ();
                    type ViewModel = $view_model;
                    type Effect = Effect;

                    fn update(
                        &self,
                        _event: Event,
                        _model: &mut Self::Model,
                    ) -> Command<Effect, Event> {
                        Command::done()
                    }

                    fn view(&self, _model: &Self::Model) -> Self::ViewModel {
                        Default::default()
                    }
                }
            }
        };
    }

    child!(list, Vec<super::Shared>);
    child!(maybe, Option<super::Shared>);

    /// The fix that the error gives: `Owned` has its own namespace, and each
    /// child's `ViewModel` is a struct that holds the collection.
    pub mod fixed {
        use crux_core::{Command, macros::effect, render::RenderOperation};
        use facet::Facet;

        #[derive(Facet)]
        #[facet(facet_generate_attrs::namespace = "Owned")]
        pub struct Owned {
            pub id: u32,
        }

        #[derive(Facet, Default)]
        pub struct ListView {
            pub items: Vec<Owned>,
        }

        #[derive(Facet, Default)]
        pub struct MaybeView {
            pub item: Option<Owned>,
        }

        child!(list, super::ListView);
        child!(maybe, super::MaybeView);

        #[derive(Facet)]
        #[repr(C)]
        #[allow(dead_code)]
        pub enum Event {
            List(list::Event),
            Maybe(maybe::Event),
        }

        #[derive(Facet, Default)]
        pub struct ViewModel {
            pub list: ListView,
            pub maybe: MaybeView,
        }

        #[effect(facet_typegen)]
        pub enum Effect {
            Render(RenderOperation),
            #[effect(nested(app = list::App))]
            List(list::Effect),
            #[effect(nested(app = maybe::App))]
            Maybe(maybe::Effect),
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
                ViewModel::default()
            }
        }
    }

    #[derive(Facet)]
    #[repr(C)]
    #[allow(dead_code)]
    pub enum Event {
        List(list::Event),
        Maybe(maybe::Event),
    }

    #[derive(Facet)]
    pub struct ViewModel;

    #[effect(facet_typegen)]
    pub enum Effect {
        Render(RenderOperation),
        #[effect(nested(app = list::App))]
        List(list::Effect),
        #[effect(nested(app = maybe::App))]
        Maybe(maybe::Effect),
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
}

/// The pins of `Vec<Shared>` and `Option<Shared>` both go to `Shared`, with
/// two namespaces. The message names `Shared` and gives a fix.
#[test]
fn two_children_that_hold_one_struct_through_collections_are_rejected() {
    let Err(error) = TypeRegistry::new().register_app::<shared_through_collections::App>() else {
        panic!("expected `Shared` to be in two namespaces");
    };
    assert!(
        error.to_string().contains(
            "`typegen::facet_nested_effect::shared_through_collections::Shared`, which \
             `core::option::Option<typegen::facet_nested_effect::shared_through_collections::Shared>` \
             holds, can't go in the namespace `Maybe`, because it is already in the namespace \
             `List`. Make the `Event` or the `ViewModel` of the nested app a struct with a field \
             of type `core::option::Option<typegen::facet_nested_effect::shared_through_collections::Shared>`, \
             and give `typegen::facet_nested_effect::shared_through_collections::Shared` a \
             namespace of its own with `#[facet(fg::namespace = \"...\")]`. Cause: "
        ),
        "unexpected error: {error}"
    );
}

/// The fix that the error above gives works.
#[test]
fn two_children_that_hold_one_struct_with_its_own_namespace_are_accepted() {
    let names = registered(
        TypeRegistry::new()
            .register_app::<shared_through_collections::fixed::App>()
            .expect("should register the host app")
            .build()
            .expect("should build the registry"),
    );
    for name in ["Owned::Owned", "List::ListView", "Maybe::MaybeView"] {
        assert!(
            names.iter().any(|n| n == name),
            "expected {name} in {names:?}"
        );
    }
}

/// A host with a handler group and a nested effect.
mod grouped_host {
    #![allow(clippy::unsafe_derive_deserialize)]

    use crux_core::{Command, macros::effect, render::RenderOperation};
    use crux_http::protocol::HttpRequest;
    use facet::Facet;

    use super::account;

    #[derive(Facet)]
    #[repr(C)]
    #[allow(dead_code)]
    pub enum Event {
        Account(account::Event),
    }

    #[derive(Facet)]
    pub struct ViewModel {
        pub account: account::ViewModel,
    }

    #[effect(facet_typegen)]
    pub enum Effect {
        Render(RenderOperation),
        #[typegen(group = "Network")]
        Http(HttpRequest),
        #[effect(nested(app = account::App))]
        Account(account::Effect),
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
            ViewModel {
                account: account::ViewModel { signed_in: false },
            }
        }
    }
}

/// The handler of the shell has one property for the group and one for the
/// nested effect. It forwards the methods of the group, and the methods of the
/// nested effect stay in the handler of the child.
const SWIFT_GROUPED_SHELL: &str = r"import Account
import App
import CruxHttp

@available(macOS 10.15, iOS 13.0, tvOS 13.0, watchOS 6.0, *)
struct HostHandler: App.GroupedEffectHandler {
    let network: any App.NetworkHandler
    let account: any Account.EffectHandler
}

@available(macOS 10.15, iOS 13.0, tvOS 13.0, watchOS 6.0, *)
func dispatcher(
    network: any App.NetworkHandler,
    account: any Account.EffectHandler
) -> App.EffectDispatcher {
    App.EffectDispatcher(handler: HostHandler(network: network, account: account)) { _, _ in }
}
";

#[test]
fn swift_forwards_a_group_next_to_a_nested_effect() {
    let dir = tempfile::tempdir().expect("should create a temp dir");
    TypeRegistry::new()
        .register_app::<grouped_host::App>()
        .expect("should register the host app")
        .build()
        .expect("should build the registry")
        .swift(&Config::builder("App", dir.path()).build())
        .expect("swift type generation should succeed");
    let package = dir.path().join("App");
    add_shell_target(&package, SWIFT_GROUPED_SHELL);

    swift_build(&package);
}
