#[cfg(feature = "facet_typegen")]
mod facet_shared {
    // `#[derive(Facet)]` generates `unsafe` methods.
    #![allow(clippy::unsafe_derive_deserialize)]

    use crux_core::{
        Command,
        macros::{Operation, effect},
        render::RenderOperation,
    };
    use facet::Facet;
    use serde::{Deserialize, Serialize};

    #[derive(Facet)]
    #[repr(C)]
    pub enum Event {
        None,
    }

    #[derive(Facet)]
    pub struct ViewModel;

    #[derive(Operation, Facet, Debug, Clone, Serialize, Deserialize)]
    #[operation(request, output = GetResult)]
    pub struct Get {
        pub key: String,
    }

    #[derive(Operation, Facet, Debug, Clone, Serialize, Deserialize)]
    #[operation(notify)]
    pub struct Publish(pub Vec<u8>);

    #[derive(Operation, Facet, Debug, Clone, Serialize, Deserialize)]
    #[operation(stream, output = Message)]
    pub struct Subscribe;

    /// An operation whose output lives in a namespace of its own, which is what
    /// the generated handler signature has to be able to name from inside the
    /// module's own package.
    #[derive(Operation, Facet, Debug, Clone, Serialize, Deserialize)]
    #[operation(request, output = Presence)]
    #[facet(facet_generate_attrs::namespace = "Kit")]
    pub struct Probe;

    #[derive(Facet, Debug, Clone, Serialize, Deserialize)]
    #[repr(C)]
    #[facet(facet_generate_attrs::namespace = "Kit")]
    pub enum Presence {
        Present,
        Absent,
    }

    /// An operation that declares no kind, so the shell resolves it by hand.
    #[derive(Facet, Debug, Clone, Serialize, Deserialize)]
    pub struct Legacy {
        pub topic: String,
    }

    impl crux_core::capability::Operation for Legacy {
        type Output = Message;
    }

    #[derive(Facet, Debug, Clone, Serialize, Deserialize)]
    pub struct Message {
        pub body: Vec<u8>,
    }

    #[derive(Facet, Debug, Clone, Serialize, Deserialize)]
    #[repr(C)]
    pub enum GetResult {
        Ok(Vec<u8>),
        Err(StoreError),
    }

    #[derive(Facet, Debug, Clone, Serialize, Deserialize)]
    #[repr(C)]
    pub enum StoreError {
        NotFound,
    }

    #[effect(facet_typegen)]
    pub enum Effect {
        Render(RenderOperation),
        Get(Get),
        Publish(Publish),
        Subscribe(Subscribe),
        Probe(Probe),
        Legacy(Legacy),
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

    #[derive(Facet)]
    #[repr(C)]
    pub enum OtherEvent {
        None,
    }

    #[derive(Facet)]
    pub struct OtherViewModel;

    /// A second app over the same effect, for checking that a registry
    /// rejects a second app.
    #[derive(Default)]
    pub struct OtherApp;

    impl crux_core::App for OtherApp {
        type Event = OtherEvent;
        type Model = ();
        type ViewModel = OtherViewModel;
        type Effect = Effect;

        fn update(
            &self,
            _event: OtherEvent,
            _model: &mut Self::Model,
        ) -> Command<Effect, OtherEvent> {
            Command::done()
        }

        fn view(&self, _model: &Self::Model) -> Self::ViewModel {
            OtherViewModel
        }
    }
}

#[cfg(feature = "facet_typegen")]
mod facet_test {
    use std::fs;

    use crux_core::{
        OperationKind,
        type_generation::facet::{
            BoltFfi, Config, DEFAULT_TYPESCRIPT_VERSION, Export, Format, PackageLocation,
            TypeGenError, TypeRegistry,
        },
    };

    use super::{
        facet_shared::{App, OtherApp},
        toolchain::{build, kotlinc_build},
    };

    #[test]
    fn register_app_records_event_and_view_model() {
        let mut registry = TypeRegistry::new();
        let generator = registry
            .register_app::<App>()
            .expect("should register the app")
            .build()
            .expect("should build the registry");

        let app = generator.app().expect("the app should be recorded");
        assert_eq!(app.event.name, "Event");
        assert_eq!(app.view_model.name, "ViewModel");
    }

    /// The generated `Core` and the bridge types have fixed names, so a
    /// registry holds one app.
    #[test]
    fn a_second_app_is_rejected() {
        let mut registry = TypeRegistry::new();
        registry
            .register_app::<App>()
            .expect("should register the first app");

        let Err(TypeGenError::Generation(message)) = registry.register_app::<OtherApp>() else {
            panic!("expected a generation error for the second app");
        };
        assert!(
            message.contains("a TypeRegistry holds one app"),
            "unexpected message: {message}"
        );
        assert!(
            message.contains("OtherApp"),
            "unexpected message: {message}"
        );
    }

    /// An effect that is registered through its own `Export`, and not through
    /// `register_app`, has no `Request` type and no app.
    #[test]
    fn an_effect_without_an_app_is_rejected() {
        let mut registry = TypeRegistry::new();
        <super::facet_shared::Effect as Export>::register_types(&mut registry)
            .expect("should register the effect");

        let Err(TypeGenError::Generation(message)) = registry.build() else {
            panic!("expected a generation error");
        };
        assert!(
            message.contains("the effect `ROOT::Effect` is registered, but no app is"),
            "unexpected message: {message}"
        );
        assert!(
            message.contains("TypeRegistry::register_app"),
            "unexpected message: {message}"
        );
    }

    /// The plugins generate the handler API for one effect, so a registry
    /// holds one effect.
    #[test]
    fn a_second_effect_is_rejected() {
        let mut registry = TypeRegistry::new();
        registry
            .register_app::<App>()
            .expect("should register the app");
        <super::facet_clash_test::feature::Effect as Export>::register_types(&mut registry)
            .expect("should register the second effect");

        let Err(TypeGenError::Generation(message)) = registry.build() else {
            panic!("expected a generation error");
        };
        assert!(
            message.contains("a TypeRegistry holds one effect"),
            "unexpected message: {message}"
        );
        assert!(
            message.contains("`ROOT::Effect` and `Feature::Effect`"),
            "unexpected message: {message}"
        );
    }

    #[test]
    fn a_render_variant_is_recorded() {
        let generator = TypeRegistry::new()
            .register_app::<App>()
            .expect("should register the app")
            .build()
            .expect("should build the registry");

        let flags: Vec<_> = generator.effects()[0]
            .variants
            .iter()
            .map(|variant| (variant.ident.as_str(), variant.render))
            .collect();

        assert_eq!(
            flags,
            vec![
                ("Render", true),
                ("Get", false),
                ("Publish", false),
                ("Subscribe", false),
                ("Probe", false),
                ("Legacy", false),
            ]
        );
    }

    #[test]
    fn effect_variants_carry_their_declared_operation_kind() {
        let generator = TypeRegistry::new()
            .register_app::<App>()
            .expect("should register the app")
            .build()
            .expect("should build the registry");

        let [effect] = generator.effects() else {
            panic!("expected exactly one effect, got {:?}", generator.effects());
        };

        assert_eq!(effect.effect.name, "Effect");

        let kinds: Vec<_> = effect
            .variants
            .iter()
            .map(|variant| (variant.ident.as_str(), variant.kind))
            .collect();

        assert_eq!(
            kinds,
            vec![
                ("Render", Some(OperationKind::Notify)),
                ("Get", Some(OperationKind::Request)),
                ("Publish", Some(OperationKind::Notify)),
                ("Subscribe", Some(OperationKind::Stream)),
                ("Probe", Some(OperationKind::Request)),
                ("Legacy", None),
            ]
        );
    }

    #[test]
    fn a_request_variant_records_the_type_it_resolves_with() {
        let generator = TypeRegistry::new()
            .register_app::<App>()
            .expect("should register the app")
            .build()
            .expect("should build the registry");

        let get = generator.effects()[0]
            .variants
            .iter()
            .find(|variant| variant.ident == "Get")
            .expect("`Get` should be recorded");

        let Some(Format::TypeName(name)) = &get.output else {
            panic!("expected a named output, got {:?}", get.output);
        };
        assert_eq!(name.name, "GetResult");

        // A notification is never resolved, so it records no output.
        let render = generator.effects()[0]
            .variants
            .iter()
            .find(|variant| variant.ident == "Render")
            .expect("`Render` should be recorded");
        assert_eq!(render.output, None);
    }

    /// `StoreError` is only reachable through `GetResult::Err`, and nothing
    /// names it: the registry walks the output's shape and finds it itself.
    #[test]
    fn nested_output_types_are_registered_without_being_named() {
        let registry = TypeRegistry::new()
            .register_app::<App>()
            .expect("should register the app")
            .build()
            .expect("should build the registry")
            .registry();

        for name in ["Get", "GetResult", "StoreError", "Publish", "Effect"] {
            assert!(
                registry.keys().any(|key| key.name == name),
                "expected {name} in the registry, got {:?}",
                registry.keys().collect::<Vec<_>>()
            );
        }
    }

    // -----------------------------------------------------------------------
    // The real code generators, end to end
    // -----------------------------------------------------------------------

    fn generator() -> crux_core::type_generation::facet::CodeGenerator {
        TypeRegistry::new()
            .register_app::<App>()
            .expect("should register the app")
            .build()
            .expect("should build the registry")
    }

    /// Every generated module should carry the operation kinds and the handler
    /// API, whatever the language spells them.
    fn assert_generated(source: &str, expected: &[&str]) {
        for fragment in expected {
            assert!(
                source.contains(fragment),
                "expected the generated source to contain `{fragment}`:\n{source}"
            );
        }
    }

    #[test]
    fn generates_swift() {
        let dir = tempfile::tempdir().expect("should create a temp dir");
        generator()
            .swift(&Config::builder("App", dir.path()).build())
            .expect("swift type generation should succeed");

        let source = fs::read_to_string(dir.path().join("App/Sources/App/App.swift"))
            .expect("should write a Swift module");

        assert_generated(
            &source,
            &[
                "public enum OperationKind: Hashable, Sendable {",
                "public var operationKind: OperationKind? {",
                "public struct EffectSink<Item>: Sendable {",
                "public protocol EffectHandler: Sendable {",
                "func render(_ operation: CruxCore.RenderOperation)",
                "func get(_ operation: Get) async -> GetResult",
                "func subscribe(_ operation: Subscribe, into sink: EffectSink<Message>)",
                "func legacy(_ operation: Legacy, requestId: UInt32,",
                "public struct EffectDispatcher: Sendable {",
                "public func dispatch(_ effect: Effect, id: UInt32) {",
                "extension EffectDispatcher {",
                "public func dispatch(_ request: Request) {",
                "extension EffectHandler {",
                "public func render(_ operation: CruxCore.RenderOperation) {}",
                "import Observation",
                "public protocol CoreBridge: Sendable {",
                "@available(macOS 14.0, iOS 17.0, tvOS 17.0, watchOS 10.0, *)",
                "@Observable",
                "public final class Core {",
                "public private(set) var view: ViewModel",
                "public init(bridge: any CoreBridge, handler: any EffectHandler) {",
                "public func update(_ event: Event) {",
                "public func process(bytes: [UInt8]) {",
                "public func process(_ requests: [Request]) {",
            ],
        );
    }

    #[test]
    fn generates_kotlin() {
        let dir = tempfile::tempdir().expect("should create a temp dir");
        generator()
            .kotlin(&Config::builder("com.example.shared", dir.path()).build())
            .expect("kotlin type generation should succeed");

        let source = fs::read_to_string(dir.path().join("com/example/shared/Shared.kt"))
            .expect("should write a Kotlin module");

        assert_generated(
            &source,
            &[
                "enum class OperationKind {",
                "val Effect.operationKind: OperationKind?",
                "fun interface EffectSink<in T> {",
                "interface EffectHandler {",
                "suspend fun get(operation: com.example.shared.Get): com.example.shared.GetResult",
                // A sibling namespace has to be named from the root package: a
                // bare `Kit.Presence` does not resolve from inside
                // `com.example.shared`.
                "suspend fun probe(operation: com.example.shared.Kit.Probe): com.example.shared.Kit.Presence",
                "fun subscribe(operation: com.example.shared.Subscribe, sink: EffectSink<com.example.shared.Message>)",
                "fun legacy(operation: com.example.shared.Legacy, requestId: UInt, resolve: (ByteArray) -> Unit)",
                "class EffectDispatcher(",
                "suspend fun dispatch(effect: Effect, id: UInt) {",
                "suspend fun EffectDispatcher.dispatch(request: Request) = dispatch(request.effect, request.id)",
                "import kotlinx.coroutines.flow.StateFlow",
                "interface CoreBridge {",
                "class Core(",
                "private val scope: CoroutineScope,",
                "val view: StateFlow<com.example.shared.ViewModel> = _view.asStateFlow()",
                "fun update(event: com.example.shared.Event) {",
                "fun process(bytes: ByteArray) {",
                "fun process(requests: List<Request>) {",
            ],
        );
    }

    #[test]
    fn generates_csharp() {
        let dir = tempfile::tempdir().expect("should create a temp dir");
        generator()
            .csharp(&Config::builder("Example.Shared", dir.path()).build())
            .expect("c# type generation should succeed");

        let source = fs::read_to_string(dir.path().join("Example/Shared/Shared.cs"))
            .expect("should write a C# module");

        assert_generated(
            &source,
            &[
                "public enum OperationKind",
                "public Example.Shared.OperationKind? OperationKind => this switch",
                "public interface IEffectSink<in T>",
                "public interface IEffectHandler",
                "Task<Example.Shared.GetResult> Get(Example.Shared.Get operation);",
                "void Subscribe(Example.Shared.Subscribe operation, IEffectSink<Example.Shared.Message> sink);",
                "Task<Example.Shared.Kit.Presence> Probe(Example.Shared.Kit.Probe operation);",
                // A C# `enum` has no methods, so a unit-only output is written
                // through its companion class, which the lookup finds only in
                // the emitter's spelling.
                "Example.Shared.Kit.PresenceBincode.Serialize(output, serializer);",
                "void Legacy(Example.Shared.Legacy operation, uint requestId, Action<byte[]> resolve);",
                "public sealed class EffectDispatcher",
                "public void Dispatch(Example.Shared.Effect effect, uint id)",
                "public static class EffectDispatcherExtensions",
                "public static void Dispatch(this EffectDispatcher dispatcher, Example.Shared.Request request)",
                "using System.ComponentModel;",
                "public interface ICoreBridge",
                "public sealed class Core : INotifyPropertyChanged",
                "public event PropertyChangedEventHandler? PropertyChanged;",
                "public Core(ICoreBridge bridge, IEffectHandler handler)",
                "public void Update(Example.Shared.Event @event)",
                "Example.Shared.EventBincode.Serialize(@event, serializer);",
                "public void Process(byte[] bytes)",
                "public void Process(IReadOnlyList<Example.Shared.Request> requests)",
            ],
        );
    }

    /// Runs `pnpm` and `tsc`, so this is a real compile of the generated
    /// TypeScript, not just a string check.
    #[test]
    fn generates_typescript() {
        let dir = tempfile::tempdir().expect("should create a temp dir");
        generator()
            .typescript(&Config::builder("shared_types", dir.path()).build())
            .expect("typescript type generation should succeed");

        let source = fs::read_to_string(dir.path().join("shared_types.ts"))
            .expect("should write a TypeScript module");

        assert_generated(
            &source,
            &[
                r#"import { BincodeSerializer } from "./bincode";"#,
                r#"export type OperationKind = "notify" | "request" | "stream";"#,
                "export function effectOperationKind(effect: Effect): OperationKind | undefined {",
                "export interface EffectSink<T> {",
                "export interface EffectHandler {",
                "get(operation: Get): Promise<GetResult>;",
                "subscribe(operation: Subscribe, sink: EffectSink<Message>): void;",
                "legacy(operation: Legacy, requestId: number, resolve: (bytes: Uint8Array) => void): void;",
                "export class EffectDispatcher {",
                "public dispatch(request: { readonly id: number; readonly effect: Effect }): void;",
                "public dispatch(effect: Effect, id: number): void;",
                r#"import { BincodeDeserializer } from "./bincode";"#,
                "render?(operation: CruxCore.RenderOperation): void;",
                "export interface CoreBridge {",
                "export class Core {",
                "public update(event: Event): void {",
                "public processBytes(bytes: Uint8Array): void {",
                "public process(requests: Request[]): void {",
            ],
        );

        assert!(
            dir.path().join("shared_types.d.ts").exists(),
            "tsc should have emitted declarations, so the generated module compiles"
        );
    }

    /// The `exports` map lets Node.js resolve the package and its subpaths
    /// with the ES module resolver. A second run must not use the lockfile
    /// of an earlier run.
    #[test]
    fn the_generated_typescript_package_exports_its_modules() {
        let dir = tempfile::tempdir().expect("should create a temp dir");
        let config = Config::builder("shared_types", dir.path()).build();
        generator()
            .typescript(&config)
            .expect("typescript type generation should succeed");

        // `pnpm install` fails with this lockfile, because the lockfile has
        // no entry for the version that it names. The run succeeds only if
        // the generator removes the lockfile first.
        fs::write(
            dir.path().join("pnpm-lock.yaml"),
            "lockfileVersion: '9.0'\n\nimporters:\n  .:\n    devDependencies:\n      typescript:\n        specifier: ^1.0.0\n        version: 1.0.0\n",
        )
        .expect("should write a stale lockfile");
        generator()
            .typescript(&config)
            .expect("a second run should replace the stale lockfile");

        let manifest =
            fs::read_to_string(dir.path().join("package.json")).expect("should write package.json");
        let json: serde_json::Value =
            serde_json::from_str(&manifest).expect("package.json should be valid JSON");

        assert_eq!(json["name"], "shared_types");
        assert_eq!(
            json["devDependencies"]["typescript"], DEFAULT_TYPESCRIPT_VERSION,
            "the fields that the installer wrote should stay"
        );
        assert_eq!(json["main"], "./shared_types.js");
        assert_eq!(json["types"], "./shared_types.d.ts");
        assert_eq!(
            json["exports"],
            serde_json::json!({
                ".": { "types": "./shared_types.d.ts", "default": "./shared_types.js" },
                "./*": { "types": "./*.d.ts", "default": "./*.js" },
                "./bincode": { "types": "./bincode/index.d.ts", "default": "./bincode/index.js" },
                "./serde": { "types": "./serde/index.d.ts", "default": "./serde/index.js" },
                "./package.json": "./package.json",
            })
        );

        // Node.js and TypeScript use the first condition that matches, so
        // `types` must come before `default` in the file.
        let types = manifest
            .find(r#""types": "./*.d.ts""#)
            .expect("should export ./*");
        let default = manifest
            .find(r#""default": "./*.js""#)
            .expect("should export ./*");
        assert!(types < default, "`types` must come before `default`");

        for module in [
            "shared_types.js",
            "bincode/index.js",
            "serde/index.js",
            "package.json",
        ] {
            assert!(
                dir.path().join(module).exists(),
                "every export target should exist, but {module} does not"
            );
        }
    }

    /// `typescript_version` sets the range of the `typescript` dev dependency,
    /// and `tsc` from that range builds the package.
    #[test]
    fn typescript_version_sets_the_dev_dependency() {
        let dir = tempfile::tempdir().expect("should create a temp dir");
        generator()
            .typescript_version("~6.0.3")
            .typescript(&Config::builder("shared_types", dir.path()).build())
            .expect("typescript type generation should succeed");

        let manifest =
            fs::read_to_string(dir.path().join("package.json")).expect("should write package.json");
        let json: serde_json::Value =
            serde_json::from_str(&manifest).expect("package.json should be valid JSON");
        assert_eq!(json["devDependencies"]["typescript"], "~6.0.3");
    }

    /// `typescript()` fails unless `tsc` accepts the module, so success means
    /// it type-checks. `Probe` resolves with `Kit.Presence`, a unit-only enum
    /// in another namespace, which the dispatcher has to serialize through its
    /// free function rather than a method it lacks.
    #[test]
    fn the_generated_typescript_type_checks() {
        let dir = tempfile::tempdir().expect("should create a temp dir");
        generator()
            .typescript(&Config::builder("shared_types", dir.path()).build())
            .expect("tsc should type-check the generated module");
    }

    /// A package `tsc` rejects fails generation, rather than surfacing only in
    /// the shell's build. The installer leaves other files in the output
    /// directory alone, and the tsconfig includes every `.ts` file in it, so a
    /// file that does not type-check is enough.
    #[test]
    fn typescript_fails_when_tsc_rejects_the_package() {
        let dir = tempfile::tempdir().expect("should create a temp dir");
        fs::write(
            dir.path().join("broken.ts"),
            "export const broken: number = \"not a number\";\n",
        )
        .expect("should write a file that does not type-check");

        let error = generator()
            .typescript(&Config::builder("shared_types", dir.path()).build())
            .expect_err("tsc should reject the package");

        match error {
            TypeGenError::CommandFailed { command, status } => {
                assert_eq!(command, "pnpm exec tsc --build");
                assert!(!status.success());
            }
            other => panic!("expected `CommandFailed`, got {other:?}"),
        }
    }

    /// The same for C#, whose unit-only enums keep their bincode entry points
    /// in a companion class — for `Kit.Presence`, and for the app's `Event`,
    /// both named from the dotted `Example.Shared`.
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

    /// The shell compiles the generated Kotlin in its own Gradle module, so
    /// type generation writes no `build.gradle.kts`. Kotlin 2.4 tries to
    /// compile a `.kts` file in a source directory as a script, so type
    /// generation also removes the file that an earlier version wrote.
    #[test]
    fn kotlin_generation_writes_no_gradle_build_script() {
        let dir = tempfile::tempdir().expect("should create a temp dir");
        let script = dir.path().join("build.gradle.kts");
        fs::write(&script, "// written by an earlier version\n")
            .expect("should write the stale build script");

        generator()
            .kotlin(&Config::builder("com.example.shared", dir.path()).build())
            .expect("kotlin type generation should succeed");

        assert!(
            !script.exists(),
            "expected no `build.gradle.kts` in the generated directory"
        );
    }

    /// The same for Kotlin. The `EffectHandler` and `Core` name the root
    /// types from `com.example.shared`, and `Kit.Presence` from its own
    /// package below it. A bare `Kit.Presence` does not resolve there, so
    /// only `kotlinc` can tell if the spelling is correct.
    #[test]
    fn the_generated_kotlin_compiles() {
        let dir = tempfile::tempdir().expect("should create a temp dir");
        generator()
            .kotlin(&Config::builder("com.example.shared", dir.path()).build())
            .expect("kotlin type generation should succeed");

        kotlinc_build(dir.path());
    }

    /// Reads the Swift module a `CodeGenerator` writes, for the tests that
    /// only care about what is and is not in it.
    fn swift_source(generator: &crux_core::type_generation::facet::CodeGenerator) -> String {
        let dir = tempfile::tempdir().expect("should create a temp dir");
        generator
            .swift(&Config::builder("App", dir.path()).build())
            .expect("swift type generation should succeed");

        fs::read_to_string(dir.path().join("App/Sources/App/App.swift"))
            .expect("should write a Swift module")
    }

    // -----------------------------------------------------------------------
    // Bridging to the BoltFFI bindings
    // -----------------------------------------------------------------------

    /// Swift is the language that needs the most from the installer: a
    /// companion file, a package dependency, a target dependency and a
    /// deployment-target floor.
    #[test]
    fn generates_swift_ffi_bridge() {
        let dir = tempfile::tempdir().expect("should create a temp dir");
        generator()
            .boltffi(BoltFfi::new().swift("Shared"))
            .swift(
                &Config::builder("App", dir.path())
                    .platform(".iOS(.v16)")
                    .platform(".macOS(.v13)")
                    .build(),
            )
            .expect("swift type generation should succeed");

        let manifest = fs::read_to_string(dir.path().join("App/Package.swift"))
            .expect("should write a package manifest");
        assert_generated(
            &manifest,
            &[
                "platforms: [.iOS(.v16), .macOS(.v13)],",
                r#".package(path: "../Shared")"#,
                r#".product(name: "Shared", package: "Shared")"#,
            ],
        );

        let bridge = fs::read_to_string(dir.path().join("App/Sources/App/FfiBridge.swift"))
            .expect("should write the bridge beside the module");
        assert_generated(
            &bridge,
            &[
                "import Foundation",
                "import Shared",
                "public struct FfiBridge: CoreBridge, @unchecked Sendable {",
                "private let ffi = Shared.CoreFfi()",
                "[UInt8](ffi.update(data: Data(event)))",
            ],
        );

        let source = fs::read_to_string(dir.path().join("App/Sources/App/App.swift"))
            .expect("should write a Swift module");
        assert_generated(
            &source,
            &["public convenience init(handler: any EffectHandler) {"],
        );
        // The FFI module is named by the bridge alone.
        assert!(!source.contains("import Shared"));
    }

    /// Without the configuration nothing changes: no bridge, no dependency, no
    /// platforms.
    #[test]
    fn swift_without_boltffi_has_no_bridge() {
        let dir = tempfile::tempdir().expect("should create a temp dir");
        generator()
            .swift(&Config::builder("App", dir.path()).build())
            .expect("swift type generation should succeed");

        assert!(!dir.path().join("App/Sources/App/FfiBridge.swift").exists());

        let manifest = fs::read_to_string(dir.path().join("App/Package.swift"))
            .expect("should write a package manifest");
        assert!(!manifest.contains("platforms:"));
        assert!(!manifest.contains("../Shared"));

        let source = fs::read_to_string(dir.path().join("App/Sources/App/App.swift"))
            .expect("should write a Swift module");
        assert!(!source.contains("FfiBridge"));
        assert!(!source.contains("convenience init"));
    }

    #[test]
    fn generates_kotlin_ffi_bridge() {
        let dir = tempfile::tempdir().expect("should create a temp dir");
        generator()
            .boltffi(BoltFfi::new().kotlin())
            .kotlin(&Config::builder("com.example.shared", dir.path()).build())
            .expect("kotlin type generation should succeed");

        let bridge = fs::read_to_string(dir.path().join("com/example/shared/FfiBridge.kt"))
            .expect("should write the bridge beside the module");
        assert_generated(
            &bridge,
            &[
                "package com.example.shared",
                "class FfiBridge(private val ffi: CoreFfi = CoreFfi()) : CoreBridge, AutoCloseable {",
                "override fun close() = ffi.close()",
            ],
        );
        // `CoreFfi` is in the package the file declares, so no import.
        assert!(!bridge.contains("import com.example.shared.CoreFfi"));

        let source = fs::read_to_string(dir.path().join("com/example/shared/Shared.kt"))
            .expect("should write a Kotlin module");
        assert_generated(
            &source,
            &[
                "constructor(handler: EffectHandler, scope: CoroutineScope) : this(FfiBridge(), handler, scope)",
            ],
        );
    }

    #[test]
    fn kotlin_ffi_bridge_in_another_package() {
        let dir = tempfile::tempdir().expect("should create a temp dir");
        generator()
            .boltffi(BoltFfi::new().kotlin_package("com.example.ffi"))
            .kotlin(&Config::builder("com.example.shared", dir.path()).build())
            .expect("kotlin type generation should succeed");

        let bridge = fs::read_to_string(dir.path().join("com/example/shared/FfiBridge.kt"))
            .expect("should write the bridge beside the module");
        assert_generated(&bridge, &["import com.example.ffi.CoreFfi"]);
    }

    #[test]
    fn generates_csharp_ffi_bridge() {
        let dir = tempfile::tempdir().expect("should create a temp dir");
        generator()
            .boltffi(BoltFfi::new().csharp())
            .csharp(&Config::builder("Example.Shared", dir.path()).build())
            .expect("c# type generation should succeed");

        let bridge = fs::read_to_string(dir.path().join("Example/Shared/FfiBridge.cs"))
            .expect("should write the bridge beside the module");
        assert_generated(
            &bridge,
            &[
                "namespace Example.Shared;",
                "public sealed class FfiBridge : ICoreBridge, IDisposable",
                "private readonly CoreFfi _ffi = new();",
                "public void Dispose() => _ffi.Dispose();",
            ],
        );

        let source = fs::read_to_string(dir.path().join("Example/Shared/Shared.cs"))
            .expect("should write a C# module");
        assert_generated(
            &source,
            &["public Core(IEffectHandler handler) : this(new FfiBridge(), handler) {}"],
        );
    }

    /// Runs `pnpm` and `tsc` against a stub `shared` package, so the bridge is
    /// really type-checked against the shape `BoltFFI` emits.
    #[test]
    fn generates_typescript_ffi_bridge() {
        let dir = tempfile::tempdir().expect("should create a temp dir");
        let pkg = dir.path().join("pkg");
        fs::create_dir_all(&pkg).expect("should create the stub package");
        fs::write(
            pkg.join("package.json"),
            r#"{ "name": "shared", "version": "0.1.0", "main": "./shared.js", "types": "./shared.d.ts" }"#,
        )
        .expect("should write the stub manifest");
        fs::write(pkg.join("shared.js"), "module.exports = {};\n")
            .expect("should write the stub module");
        fs::write(
            pkg.join("shared.d.ts"),
            "export declare class CoreFfi {\n\
             \x20 static new(): CoreFfi;\n\
             \x20 update(event: Uint8Array): Uint8Array;\n\
             \x20 resolve(id: number, output: Uint8Array): Uint8Array;\n\
             \x20 view(): Uint8Array;\n\
             }\n",
        )
        .expect("should write the stub declarations");

        let types = dir.path().join("types");
        generator()
            .boltffi(BoltFfi::new().typescript("shared", PackageLocation::Path("../pkg".into())))
            .typescript(&Config::builder("shared_types", &types).build())
            .expect("tsc should type-check the generated module");

        let manifest =
            fs::read_to_string(types.join("package.json")).expect("should write a package.json");
        assert_generated(&manifest, &[r#""shared": "file:../pkg""#]);

        let source =
            fs::read_to_string(types.join("shared_types.ts")).expect("should write a TS module");
        assert_generated(
            &source,
            &[
                r#"import * as boltffi from "shared";"#,
                "export class FfiBridge implements CoreBridge {",
                "private readonly ffi = boltffi.CoreFfi.new();",
                "public static async create(",
                "await (boltffi as unknown as { initialized: Promise<void> }).initialized;",
            ],
        );

        assert!(
            types.join("shared_types.d.ts").exists(),
            "tsc should have emitted declarations, so the generated module compiles"
        );
    }

    /// The bridge is part of the generated `Core`, so asking for one without a
    /// `Core` is an error rather than a silent no-op.
    #[test]
    fn boltffi_needs_the_core() {
        let dir = tempfile::tempdir().expect("should create a temp dir");
        let error = generator()
            .without_core()
            .boltffi(BoltFfi::new().swift("Shared"))
            .swift(&Config::builder("App", dir.path()).build())
            .expect_err("should reject the configuration");

        let crux_core::type_generation::facet::TypeGenError::Generation(message) = error else {
            panic!("expected a generation error");
        };
        assert!(
            message.contains("`boltffi`"),
            "unexpected message: {message}"
        );
        assert!(
            message.contains("without_core()"),
            "unexpected message: {message}"
        );
    }

    #[test]
    fn effect_handlers_can_be_turned_off() {
        let source = swift_source(&generator().without_effect_handlers());

        assert!(!source.contains("EffectHandler"));
        assert!(!source.contains("EffectDispatcher"));
        // `Core` is built on the dispatcher, so it goes too.
        assert!(!source.contains("CoreBridge"));
        assert!(!source.contains("public final class Core {"));
        // The kind accessor stays: a shell dispatching by hand still has to
        // know how many times to resolve.
        assert!(source.contains("public enum OperationKind: Hashable, Sendable {"));
        assert!(source.contains("public var operationKind: OperationKind? {"));
    }

    /// The kind accessor is a property *inside* the effect record, which the
    /// emitter does not declare `partial`, so a shell that turns the handler
    /// API off is the one configuration where it could be left stranded.
    #[test]
    fn csharp_compiles_without_the_effect_handler_api() {
        let dir = tempfile::tempdir().expect("should create a temp dir");
        generator()
            .without_effect_handlers()
            .csharp(&Config::builder("Example.Shared", dir.path()).build())
            .expect("c# type generation should succeed");

        let source = fs::read_to_string(dir.path().join("Example/Shared/Shared.cs"))
            .expect("should write a C# module");
        assert!(source.contains("public enum OperationKind"));
        assert!(source.contains("public Example.Shared.OperationKind? OperationKind"));
        assert!(!source.contains("IEffectHandler"));

        build(
            "dotnet",
            &["build", "--nologo"].map(std::ffi::OsStr::new),
            dir.path(),
        );
    }

    #[test]
    fn core_can_be_turned_off() {
        let source = swift_source(&generator().without_core());

        assert!(source.contains("public protocol EffectHandler: Sendable {"));
        assert!(source.contains("public struct EffectDispatcher: Sendable {"));
        assert!(!source.contains("CoreBridge"));
        assert!(!source.contains("public final class Core {"));
        // `Observation` is imported only for `Core`.
        assert!(!source.contains("import Observation"));
    }
}

/// An effect with nothing to render has no view loop to own, so it gets no
/// `Core` — but it keeps the handler API, so the shell can drive the
/// dispatcher itself.
#[cfg(feature = "facet_typegen")]
mod facet_no_render {
    use std::fs;

    use crux_core::{
        Command,
        macros::{Operation, effect},
        type_generation::facet::{BoltFfi, Config, TypeGenError, TypeRegistry},
    };
    use facet::Facet;
    use serde::{Deserialize, Serialize};

    #[derive(Facet)]
    #[repr(C)]
    pub enum Event {
        None,
    }

    #[derive(Facet)]
    pub struct ViewModel;

    #[allow(clippy::unsafe_derive_deserialize)]
    #[derive(Operation, Facet, Debug, Clone, Serialize, Deserialize)]
    #[operation(request, output = Vec<u8>)]
    pub struct Get {
        pub key: String,
    }

    #[effect(facet_typegen)]
    pub enum Effect {
        Get(Get),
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

    #[test]
    fn no_core_is_generated_without_a_render_variant() {
        let dir = tempfile::tempdir().expect("should create a temp dir");
        TypeRegistry::new()
            .register_app::<App>()
            .expect("should register the app")
            .build()
            .expect("should build the registry")
            .swift(&Config::builder("App", dir.path()).build())
            .expect("swift type generation should succeed");

        let source = fs::read_to_string(dir.path().join("App/Sources/App/App.swift"))
            .expect("should write a Swift module");

        assert!(source.contains("public protocol EffectHandler: Sendable {"));
        assert!(!source.contains("CoreBridge"));
        assert!(!source.contains("public final class Core {"));
        // `Observation` is imported only for `Core`.
        assert!(!source.contains("import Observation"));
    }

    /// …so there is nothing for a bridge to be the bridge of.
    #[test]
    fn boltffi_needs_a_render_variant() {
        let dir = tempfile::tempdir().expect("should create a temp dir");
        let error = TypeRegistry::new()
            .register_app::<App>()
            .expect("should register the app")
            .build()
            .expect("should build the registry")
            .boltffi(BoltFfi::new().swift("Shared"))
            .swift(&Config::builder("App", dir.path()).build())
            .expect_err("should reject the configuration");

        let TypeGenError::Generation(message) = error else {
            panic!("expected a generation error");
        };
        assert!(
            message.contains("`boltffi`"),
            "unexpected message: {message}"
        );
        assert!(
            message.contains("render variant"),
            "unexpected message: {message}"
        );
    }
}

/// Types only the generated shell API names. `Probe` is at the root and
/// resolves with `kit::Presence`, and the view model is in `ui`, so the
/// app's module refers to neither namespace except through the handler API and
/// `Core` — and has to import both all the same.
#[cfg(feature = "facet_typegen")]
mod facet_plugin_referenced_types {
    use std::fs;

    use crux_core::{
        Command,
        macros::{Operation, effect},
        render::RenderOperation,
        type_generation::facet::{Config, TypeRegistry},
    };
    use facet::Facet;
    use serde::{Deserialize, Serialize};

    use super::toolchain::swift_build;

    #[derive(Facet)]
    #[repr(C)]
    pub enum Event {
        None,
    }

    #[derive(Facet)]
    #[facet(facet_generate_attrs::namespace = "ui")]
    pub struct ViewModel {
        pub count: u32,
    }

    #[derive(Facet, Debug, Clone, Serialize, Deserialize)]
    #[repr(C)]
    #[facet(facet_generate_attrs::namespace = "kit")]
    pub enum Presence {
        Present,
        Absent,
    }

    #[allow(clippy::unsafe_derive_deserialize)]
    #[derive(Operation, Facet, Debug, Clone, Serialize, Deserialize)]
    #[operation(request, output = Presence)]
    pub struct Probe;

    #[effect(facet_typegen)]
    pub enum Effect {
        Render(RenderOperation),
        Probe(Probe),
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
            ViewModel { count: 0 }
        }
    }

    fn generator() -> crux_core::type_generation::facet::CodeGenerator {
        TypeRegistry::new()
            .register_app::<App>()
            .expect("should register the app")
            .build()
            .expect("should build the registry")
    }

    fn occurrences(source: &str, fragment: &str) -> usize {
        source.matches(fragment).count()
    }

    /// `typescript()` fails unless `tsc` accepts the package, so success is a
    /// compile check.
    #[test]
    fn typescript_imports_namespaces_only_the_shell_api_names() {
        let dir = tempfile::tempdir().expect("should create a temp dir");
        generator()
            .typescript(&Config::builder("shared_types", dir.path()).build())
            .expect("tsc should type-check the generated package");

        let source = fs::read_to_string(dir.path().join("shared_types.ts"))
            .expect("should write a TypeScript module");

        assert!(source.contains("probe(operation: Probe): Promise<Kit.Presence>;"));
        assert_eq!(
            occurrences(&source, "import * as Kit from"),
            1,
            "expected `Kit` imported once:\n{source}"
        );
        assert_eq!(
            occurrences(&source, "import * as Ui from"),
            1,
            "expected `Ui` imported once:\n{source}"
        );
    }

    /// Swift has to import the namespace's module and declare the target
    /// dependency on it, or the package does not build.
    #[test]
    fn swift_imports_namespaces_only_the_shell_api_names() {
        let dir = tempfile::tempdir().expect("should create a temp dir");
        generator()
            .swift(&Config::builder("App", dir.path()).build())
            .expect("swift type generation should succeed");

        let package = dir.path().join("App");
        let source = fs::read_to_string(package.join("Sources/App/App.swift"))
            .expect("should write a Swift module");
        let manifest =
            fs::read_to_string(package.join("Package.swift")).expect("should write a manifest");

        assert!(source.contains("func probe(_ operation: Probe) async -> Kit.Presence"));
        for module in ["Kit", "Ui"] {
            assert_eq!(
                occurrences(&source, &format!("import {module}\n")),
                1,
                "expected `{module}` imported once:\n{source}"
            );
        }

        let app_target = manifest
            .split(".target(")
            .skip(1)
            .find(|target| target.contains(r#"name: "App","#))
            .expect("should declare the app's target");
        for module in ["Kit", "Ui"] {
            assert!(
                app_target.contains(&format!(r#""{module}""#)),
                "expected the app's target to depend on `{module}`:\n{manifest}"
            );
        }

        swift_build(&package);
    }
}

/// The generated handler API claims a handful of names, so a shared type
/// cannot also use them.
#[cfg(feature = "facet_typegen")]
mod facet_clash_test {
    use crux_core::{
        Command,
        macros::effect,
        render::RenderOperation,
        type_generation::facet::{TypeGenError, TypeRegistry},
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

    #[test]
    fn a_type_cannot_be_called_operation_kind() {
        let error = TypeRegistry::new()
            .register_app::<App>()
            .expect("should register the app")
            .register_type::<OperationKind>()
            .expect("should register the clashing type")
            .build()
            .err()
            .expect("should reject the clashing type");

        let TypeGenError::Generation(message) = error else {
            panic!("expected a generation error");
        };
        assert!(
            message.contains("`OperationKind` is generated for the shell API"),
            "unexpected message: {message}"
        );
    }

    #[test]
    fn a_type_cannot_be_called_core() {
        let error = TypeRegistry::new()
            .register_app::<App>()
            .expect("should register the app")
            .register_type::<Core>()
            .expect("should register the clashing type")
            .build()
            .err()
            .expect("should reject the clashing type");

        let TypeGenError::Generation(message) = error else {
            panic!("expected a generation error");
        };
        assert!(
            message.contains("`Core` is generated for the shell API"),
            "unexpected message: {message}"
        );
    }

    /// `FfiBridge` is reserved whether or not `boltffi` is configured: whether
    /// a shared type clashes should not depend on how the shell is wired up.
    #[test]
    fn a_type_cannot_be_called_ffi_bridge() {
        let error = TypeRegistry::new()
            .register_app::<App>()
            .expect("should register the app")
            .register_type::<FfiBridge>()
            .expect("should register the clashing type")
            .build()
            .err()
            .expect("should reject the clashing type");

        let TypeGenError::Generation(message) = error else {
            panic!("expected a generation error");
        };
        assert!(
            message.contains("`FfiBridge` is generated for the shell API"),
            "unexpected message: {message}"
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

    /// The handler API is in the namespace of the effect, so its names are
    /// reserved there.
    #[test]
    fn a_handler_name_clashes_in_the_effect_namespace() {
        let error = TypeRegistry::new()
            .register_app::<feature::App>()
            .expect("should register the app")
            .register_type::<feature::EffectHandler>()
            .expect("should register the clashing type")
            .build()
            .err()
            .expect("should reject the clashing type");

        let TypeGenError::Generation(message) = error else {
            panic!("expected a generation error");
        };
        assert!(
            message.contains("`EffectHandler` is generated for the shell API"),
            "unexpected message: {message}"
        );
    }

    /// `Core` is in the namespace of `Request`, which is ROOT, so its name is
    /// reserved there also when the effect is in a namespace.
    #[test]
    fn core_clashes_in_root_when_the_effect_is_in_a_namespace() {
        let error = TypeRegistry::new()
            .register_app::<feature::App>()
            .expect("should register the app")
            .register_type::<Core>()
            .expect("should register the clashing type")
            .build()
            .err()
            .expect("should reject the clashing type");

        let TypeGenError::Generation(message) = error else {
            panic!("expected a generation error");
        };
        assert!(
            message.contains("`Core` is generated for the shell API"),
            "unexpected message: {message}"
        );
    }

    /// The C# class of the `Dispatch(request)` extension method is in ROOT.
    #[test]
    fn a_type_cannot_be_called_like_the_csharp_dispatch_extensions() {
        let error = TypeRegistry::new()
            .register_app::<App>()
            .expect("should register the app")
            .register_type::<EffectDispatcherExtensions>()
            .expect("should register the clashing type")
            .build()
            .err()
            .expect("should reject the clashing type");

        let TypeGenError::Generation(message) = error else {
            panic!("expected a generation error");
        };
        assert!(
            message.contains("`EffectDispatcherExtensions` is generated for the shell API"),
            "unexpected message: {message}"
        );
    }

    #[test]
    fn a_reserved_name_is_allowed_outside_its_namespace() {
        TypeRegistry::new()
            .register_app::<feature::App>()
            .expect("should register the app")
            .register_type::<feature::Core>()
            .expect("should register the effect-namespace type")
            .register_type::<EffectHandler>()
            .expect("should register the root type")
            .register_type::<other::Core>()
            .expect("should register the other-namespace type")
            .build()
            .expect("should allow reserved names outside their namespace");
    }
}

/// A request effect whose output is `()` should generate a Swift dispatcher
/// arm without a `let output =` binding of type `Void`.
#[cfg(feature = "facet_typegen")]
mod facet_swift_unit_output {
    #![allow(clippy::unsafe_derive_deserialize)]

    use std::fs;

    use crux_core::{
        Command,
        macros::{Operation, effect},
        render::RenderOperation,
        type_generation::facet::{Config, TypeRegistry},
    };
    use facet::Facet;
    use serde::{Deserialize, Serialize};

    use super::toolchain::swift_build;

    #[derive(Facet)]
    #[repr(C)]
    pub enum Event {
        None,
    }

    #[derive(Facet)]
    pub struct ViewModel;

    #[derive(Operation, Facet, Debug, Clone, Serialize, Deserialize)]
    #[operation(request, output = ())]
    pub struct Delay;

    #[effect(facet_typegen)]
    pub enum Effect {
        Render(RenderOperation),
        Delay(Delay),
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

    #[test]
    fn swift_unit_output_request_omits_output_binding() {
        let dir = tempfile::tempdir().expect("should create a temp dir");
        TypeRegistry::new()
            .register_app::<App>()
            .expect("should register the app")
            .build()
            .expect("should build the registry")
            .swift(&Config::builder("App", dir.path()).build())
            .expect("swift type generation should succeed");

        let package = dir.path().join("App");
        let source = fs::read_to_string(package.join("Sources/App/App.swift"))
            .expect("should write a Swift module");

        assert!(
            source.contains("func delay(_ operation: Delay) async -> Void"),
            "expected Void return in handler protocol:\n{source}"
        );
        assert!(
            source.contains("await handler.delay(operation)"),
            "expected awaited handler call:\n{source}"
        );
        assert!(
            !source.contains("let output = await handler.delay(operation)"),
            "expected no `let output` binding for Void result:\n{source}"
        );
        assert!(
            source.contains("try serializer.serialize_unit(value: ())"),
            "expected unit literal passed to serialize_unit:\n{source}"
        );

        swift_build(&package);
    }
}

/// An app whose effect has a variant named like the effect, and a variant
/// named `Value`. C# does not let a member have the name of the type that
/// holds it (CS0542). So the record of the variant `Effect` is
/// `Effect.Effect_`, and the property of the record `Effect.Value` is
/// `Value_`.
///
/// These tests do not compile the Kotlin. For this effect, facet-generate
/// writes a Kotlin class `Effect` inside the interface `Effect`, and `kotlinc`
/// rejects it.
#[cfg(feature = "facet_typegen")]
mod facet_variant_named_like_its_effect {
    // `#[derive(Facet)]` generates `unsafe` methods.
    #![allow(clippy::unsafe_derive_deserialize)]
    // The variant `Effect` of `Effect` is the case that these tests check.
    #![allow(clippy::enum_variant_names)]

    use crux_core::{
        Command,
        macros::{Operation, effect},
        render::RenderOperation,
        type_generation::facet::{Config, TypeRegistry},
    };
    use facet::Facet;
    use serde::{Deserialize, Serialize};

    use super::toolchain::{build, swift_build};

    #[derive(Facet)]
    #[repr(C)]
    pub enum Event {
        None,
    }

    #[derive(Facet)]
    pub struct ViewModel;

    #[derive(Operation, Facet, Debug, Clone, Serialize, Deserialize)]
    #[operation(request, output = u32)]
    pub struct Count;

    #[derive(Operation, Facet, Debug, Clone, Serialize, Deserialize)]
    #[operation(notify)]
    pub struct Measure;

    #[effect(facet_typegen)]
    pub enum Effect {
        Render(RenderOperation),
        Effect(Count),
        Value(Measure),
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

    fn generator() -> crux_core::type_generation::facet::CodeGenerator {
        TypeRegistry::new()
            .register_app::<App>()
            .expect("should register the app")
            .build()
            .expect("should build the registry")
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

    #[test]
    fn the_generated_swift_compiles() {
        let dir = tempfile::tempdir().expect("should create a temp dir");
        generator()
            .swift(&Config::builder("App", dir.path()).build())
            .expect("swift type generation should succeed");

        swift_build(&dir.path().join("App"));
    }

    /// `typescript()` fails unless `tsc` accepts the module.
    #[test]
    fn the_generated_typescript_type_checks() {
        let dir = tempfile::tempdir().expect("should create a temp dir");
        generator()
            .typescript(&Config::builder("shared_types", dir.path()).build())
            .expect("tsc should type-check the generated module");
    }
}

/// An app whose effect has a name that is not in `UpperCamelCase`. In C#, the
/// record of the effect `my_effect` is `MyEffect`. The C# module name
/// `example.shared` is also not in `UpperCamelCase`, and its namespace is
/// `Example.Shared`.
#[cfg(feature = "facet_typegen")]
mod facet_effect_named_in_snake_case {
    // `#[derive(Facet)]` generates `unsafe` methods.
    #![allow(clippy::unsafe_derive_deserialize)]
    #![allow(non_camel_case_types)]

    use crux_core::{
        Command,
        macros::{Operation, effect},
        render::RenderOperation,
        type_generation::facet::{Config, TypeRegistry},
    };
    use facet::Facet;
    use serde::{Deserialize, Serialize};

    use super::toolchain::{build, kotlinc_build, swift_build};

    #[derive(Facet)]
    #[repr(C)]
    pub enum Event {
        None,
    }

    #[derive(Facet)]
    pub struct ViewModel;

    #[derive(Operation, Facet, Debug, Clone, Serialize, Deserialize)]
    #[operation(request, output = u32)]
    pub struct Count;

    #[effect(facet_typegen)]
    pub enum my_effect {
        Render(RenderOperation),
        Count(Count),
    }

    #[derive(Default)]
    pub struct App;

    impl crux_core::App for App {
        type Event = Event;
        type Model = ();
        type ViewModel = ViewModel;
        type Effect = my_effect;

        fn update(&self, _event: Event, _model: &mut Self::Model) -> Command<my_effect, Event> {
            Command::done()
        }

        fn view(&self, _model: &Self::Model) -> Self::ViewModel {
            ViewModel
        }
    }

    fn generator() -> crux_core::type_generation::facet::CodeGenerator {
        TypeRegistry::new()
            .register_app::<App>()
            .expect("should register the app")
            .build()
            .expect("should build the registry")
    }

    #[test]
    fn the_generated_csharp_compiles() {
        let dir = tempfile::tempdir().expect("should create a temp dir");
        generator()
            .csharp(&Config::builder("example.shared", dir.path()).build())
            .expect("c# type generation should succeed");

        build(
            "dotnet",
            &["build", "--nologo"].map(std::ffi::OsStr::new),
            dir.path(),
        );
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
    fn the_generated_swift_compiles() {
        let dir = tempfile::tempdir().expect("should create a temp dir");
        generator()
            .swift(&Config::builder("App", dir.path()).build())
            .expect("swift type generation should succeed");

        swift_build(&dir.path().join("App"));
    }

    /// `typescript()` fails unless `tsc` accepts the module.
    #[test]
    fn the_generated_typescript_type_checks() {
        let dir = tempfile::tempdir().expect("should create a temp dir");
        generator()
            .typescript(&Config::builder("shared_types", dir.path()).build())
            .expect("tsc should type-check the generated module");
    }
}

/// Effects in two namespaces that carry the same capability operations
/// (crux#710). The ROOT effect and the `Feature` effect both carry
/// `RenderOperation` and `HttpRequest`. Each capability type has one home,
/// the namespace of its crate, so both effects can refer to it. ROOT and
/// `Feature` refer to the capability namespaces, and these refer to neither,
/// so the Swift package has no cycle.
///
/// The test registers the ROOT app with `register_app`. It registers the
/// types of the `Feature` effect by hand, as `#[effect(facet_typegen)]` does,
/// but it does not record the `Feature` effect with `register_effect`. A
/// registry holds one effect, and `build` rejects a second one.
#[cfg(feature = "facet_typegen")]
mod facet_effects_in_two_namespaces {
    // `#[derive(Facet)]` generates `unsafe` methods.
    #![allow(clippy::unsafe_derive_deserialize)]

    use crux_core::{
        Command,
        capability::Operation,
        macros::effect,
        render::RenderOperation,
        type_generation::facet::{Config, TypeGenError, TypeRegistry},
    };
    use crux_http::protocol::HttpRequest;
    use facet::Facet;

    use super::toolchain::{build, kotlinc_build, swift_build};

    /// The types of a feature, each in the `Feature` namespace.
    mod feature {
        #![allow(clippy::unsafe_derive_deserialize)]

        use crux_core::{macros::effect, render::RenderOperation};
        use crux_http::protocol::HttpRequest;
        use facet::Facet;

        #[derive(Facet)]
        #[repr(C)]
        #[facet(facet_generate_attrs::namespace = "Feature")]
        pub enum Event {
            Refresh,
        }

        #[derive(Facet)]
        #[facet(facet_generate_attrs::namespace = "Feature")]
        pub struct ViewModel {
            pub text: String,
        }

        #[effect(facet_typegen)]
        #[facet(facet_generate_attrs::namespace = "Feature")]
        pub enum Effect {
            Render(RenderOperation),
            Http(HttpRequest),
        }
    }

    #[derive(Facet)]
    #[repr(C)]
    pub enum Event {
        Start,
    }

    #[derive(Facet)]
    pub struct ViewModel {
        pub count: u32,
    }

    #[effect(facet_typegen)]
    pub enum Effect {
        Render(RenderOperation),
        Http(HttpRequest),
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
            ViewModel { count: 0 }
        }
    }

    /// Registers the `Feature` effect, its operations and their outputs, and
    /// the `Event` and `ViewModel` of the feature.
    fn register_feature(registry: &mut TypeRegistry) -> Result<&mut TypeRegistry, TypeGenError> {
        let registry = registry.register_in_namespace_of::<feature::EffectFfi>(|registry| {
            let registry = RenderOperation::register_types_facet(registry)?;
            HttpRequest::register_types_facet(registry)
        })?;
        registry
            .register_type::<feature::EffectFfi>()?
            .register_type::<feature::Event>()?
            .register_type::<feature::ViewModel>()
    }

    fn generator() -> crux_core::type_generation::facet::CodeGenerator {
        let mut registry = TypeRegistry::new();
        registry
            .register_app::<App>()
            .expect("should register the root app");
        register_feature(&mut registry).expect("should register the feature effect");
        registry.build().expect("should build the registry")
    }

    #[test]
    fn the_generated_swift_compiles() {
        let dir = tempfile::tempdir().expect("should create a temp dir");
        generator()
            .swift(&Config::builder("App", dir.path()).build())
            .expect("swift type generation should succeed");

        let package = dir.path().join("App");
        for module in ["App", "Feature"] {
            let path = package.join(format!("Sources/{module}/{module}.swift"));
            let source = std::fs::read_to_string(&path)
                .unwrap_or_else(|e| panic!("should read {}: {e}", path.display()));
            for import in ["import CruxCore\n", "import CruxHttp\n"] {
                assert!(
                    source.contains(import),
                    "expected `{import}` in the module `{module}`:\n{source}"
                );
            }
        }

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

    /// `typescript()` fails unless `tsc` accepts the package.
    #[test]
    fn the_generated_typescript_type_checks() {
        let dir = tempfile::tempdir().expect("should create a temp dir");
        generator()
            .typescript(&Config::builder("shared_types", dir.path()).build())
            .expect("tsc should type-check the generated package");
    }
}

/// An app whose types are all in the namespace `Feature`, as the types of a
/// package are. Its `Event`, `ViewModel`, effect and operation are in
/// `Feature`, but `Request` and `Requests` are in ROOT. The handler API goes in
/// `Feature`, and `Core`, `CoreBridge` and `dispatch(request)` go in ROOT, so
/// the generated code must build in every shell language.
#[cfg(feature = "facet_typegen")]
mod facet_namespaced_root_effect {
    // `#[derive(Facet)]` generates `unsafe` methods.
    #![allow(clippy::unsafe_derive_deserialize)]

    use std::{fs, path::Path};

    use crux_core::{
        Command,
        macros::{Operation, effect},
        render::RenderOperation,
        type_generation::facet::{Config, TypeRegistry},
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

    fn read(path: &Path) -> String {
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
    fn add_swift_shell(package: &Path, source: &str) {
        let path = package.join("Package.swift");
        let manifest = read(&path);
        let target = r#"        .target(
            name: "Shell",
            dependencies: ["App", "Feature", "CruxCore", "CruxHttp"]
        ),
"#;
        let with_shell =
            manifest.replacen("    targets: [\n", &format!("    targets: [\n{target}"), 1);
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
}

/// SPIKE: nested effects. A host app whose effect holds the effect of a
/// packaged `Account` app in a variant marked `#[effect(nested)]`. The host and
/// the child both carry `Http` and `Render`.
///
/// Only Swift supports a nested effect. The other languages reject it with an
/// error.
#[cfg(feature = "facet_typegen")]
mod facet_nested_effect {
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
        let with_shell =
            manifest.replacen("    targets: [\n", &format!("    targets: [\n{target}"), 1);
        assert_ne!(with_shell, manifest, "expected a targets list:\n{manifest}");
        std::fs::write(&path, with_shell).expect("should write the package manifest");

        let sources = package.join("Sources/Shell");
        std::fs::create_dir_all(&sources).expect("should create the shell target");
        std::fs::write(sources.join("ShellUsage.swift"), source)
            .expect("should write the shell usage");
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
                generator
                    .kotlin(&Config::builder("app", tempfile::tempdir().unwrap().path()).build()),
            ),
            (
                "C#",
                generator
                    .csharp(&Config::builder("app", tempfile::tempdir().unwrap().path()).build()),
            ),
            (
                "TypeScript",
                generator.typescript(
                    &Config::builder("app", tempfile::tempdir().unwrap().path()).build(),
                ),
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
}

/// SPIKE: nested effects. A host with no render variant of its own, and a
/// child that has one. Swift still gets a `Core`, which handles the render of
/// the child.
#[cfg(feature = "facet_typegen")]
mod facet_nested_render_only_in_the_child {
    #![allow(clippy::unsafe_derive_deserialize)]

    use crux_core::{
        Command,
        macros::effect,
        type_generation::facet::{Config, TypeRegistry},
    };
    use crux_http::protocol::HttpRequest;
    use facet::Facet;

    use super::toolchain::swift_build;

    mod account {
        use crux_core::{macros::effect, render::RenderOperation};

        #[effect(facet_typegen)]
        #[facet(facet_generate_attrs::namespace = "Account")]
        pub enum Effect {
            Render(RenderOperation),
        }
    }

    #[derive(Facet)]
    #[repr(C)]
    pub enum Event {
        Start,
    }

    #[derive(Facet)]
    pub struct ViewModel {
        pub signed_in: bool,
    }

    #[effect(facet_typegen)]
    pub enum Effect {
        Http(HttpRequest),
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
            ViewModel { signed_in: false }
        }
    }

    #[test]
    fn core_is_generated_and_compiles() {
        let dir = tempfile::tempdir().expect("should create a temp dir");
        TypeRegistry::new()
            .register_app::<App>()
            .expect("should register the host app")
            .build()
            .expect("should build the registry")
            .swift(&Config::builder("App", dir.path()).build())
            .expect("swift type generation should succeed");

        let package = dir.path().join("App");
        let source = std::fs::read_to_string(package.join("Sources/App/App.swift"))
            .expect("should write a Swift module");
        assert!(
            source.contains("public final class Core {"),
            "expected a Core:\n{source}"
        );
        assert!(
            source.contains("if case .account(.render) = request.effect {"),
            "expected Core to handle the nested render:\n{source}"
        );
        swift_build(&package);
    }

    /// The `boltffi` check matches what each language's `Core` plugin emits.
    /// Swift emits a `Core` for a render that only a nested effect has, so
    /// `boltffi` is accepted. The Kotlin `Core` handles only the render of the
    /// root effect, so it emits no `Core` for this host, and `boltffi` is an
    /// error.
    #[test]
    fn the_boltffi_check_matches_each_language() {
        use crux_core::type_generation::facet::BoltFfi;

        let generator = || {
            TypeRegistry::new()
                .register_app::<App>()
                .expect("should register the host app")
                .build()
                .expect("should build the registry")
        };

        let dir = tempfile::tempdir().expect("should create a temp dir");
        generator()
            .boltffi(BoltFfi::new().swift("Shared"))
            .swift(&Config::builder("App", dir.path()).build())
            .expect("swift type generation should succeed");

        let dir = tempfile::tempdir().expect("should create a temp dir");
        let error = generator()
            .boltffi(BoltFfi::new().kotlin())
            .kotlin(&Config::builder("com.example.app", dir.path()).build())
            .expect_err("kotlin emits no `Core` for a nested render");
        assert!(
            error.to_string().ends_with(
                "but the effect of the app has no render variant, so no `Core` is generated"
            ),
            "unexpected error: {error}"
        );
    }
}

/// SPIKE: nested effects. A child effect in the namespace of its host, with a
/// different name (`AccountEffect` beside `Effect` in ROOT). The plugins emit
/// the handler API once in each namespace, so the child would get none.
#[cfg(feature = "facet_typegen")]
mod facet_nested_effect_in_the_host_namespace {
    #![allow(clippy::unsafe_derive_deserialize)]

    use crux_core::{
        Command, macros::effect, render::RenderOperation, type_generation::facet::TypeRegistry,
    };
    use facet::Facet;

    mod child {
        use crux_core::macros::effect;
        use crux_http::protocol::HttpRequest;

        #[effect(facet_typegen)]
        pub enum AccountEffect {
            Http(HttpRequest),
        }
    }

    #[derive(Facet)]
    #[repr(C)]
    pub enum Event {
        Start,
    }

    #[derive(Facet)]
    pub struct ViewModel;

    #[effect(facet_typegen)]
    pub enum Effect {
        Render(RenderOperation),
        #[effect(nested)]
        Account(child::AccountEffect),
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

    #[test]
    fn is_rejected() {
        let mut registry = TypeRegistry::new();
        let Err(error) = registry.register_app::<App>() else {
            panic!("expected the registry to reject a nested effect in the host's namespace");
        };
        assert!(
            error
                .to_string()
                .contains("A nested effect needs its own namespace"),
            "unexpected error: {error}"
        );
    }
}

/// SPIKE: nested effects. A grandchild in the namespace of the host: the host
/// in ROOT holds `Account`, which holds `ProfileEffect` in ROOT. Each child is
/// in a namespace other than its direct host's, but two effects share ROOT.
#[cfg(feature = "facet_typegen")]
mod facet_nested_grandchild_in_the_host_namespace {
    #![allow(clippy::unsafe_derive_deserialize)]

    use crux_core::{
        Command, macros::effect, render::RenderOperation, type_generation::facet::TypeRegistry,
    };
    use facet::Facet;

    mod profile {
        use crux_core::macros::effect;
        use crux_http::protocol::HttpRequest;

        /// In ROOT, which the attribute must say: with no namespace, the
        /// type would take the namespace of `Account`, which holds it.
        #[effect(facet_typegen)]
        #[facet(facet_generate_attrs::namespace)]
        pub enum ProfileEffect {
            Http(HttpRequest),
        }
    }

    mod account {
        use crux_core::macros::effect;

        use super::profile;

        #[effect(facet_typegen)]
        #[facet(facet_generate_attrs::namespace = "Account")]
        pub enum Effect {
            #[effect(nested)]
            Profile(profile::ProfileEffect),
        }
    }

    #[derive(Facet)]
    #[repr(C)]
    pub enum Event {
        Start,
    }

    #[derive(Facet)]
    pub struct ViewModel;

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
            ViewModel
        }
    }

    #[test]
    fn is_rejected() {
        let Err(error) = TypeRegistry::new()
            .register_app::<App>()
            .expect("each child is in a namespace other than its host's")
            .build()
        else {
            panic!("expected the registry to reject two effects in ROOT");
        };
        assert!(
            error
                .to_string()
                .contains("A nested effect needs its own namespace"),
            "unexpected error: {error}"
        );
    }
}

/// SPIKE: nested effects. Two levels of nesting: the host holds `Account`,
/// which holds `Profile`. Each of the three effects has a render variant.
#[cfg(feature = "facet_typegen")]
mod facet_nested_effect_two_levels {
    #![allow(clippy::unsafe_derive_deserialize)]

    use crux_core::{
        Command,
        macros::effect,
        render::RenderOperation,
        type_generation::facet::{Config, TypeRegistry},
    };
    use facet::Facet;

    use super::toolchain::swift_build;

    mod profile {
        use crux_core::{macros::effect, render::RenderOperation};
        use crux_http::protocol::HttpRequest;

        #[effect(facet_typegen)]
        #[facet(facet_generate_attrs::namespace = "Profile")]
        pub enum Effect {
            Http(HttpRequest),
            Render(RenderOperation),
        }
    }

    mod account {
        use crux_core::{macros::effect, render::RenderOperation};

        use super::profile;

        #[effect(facet_typegen)]
        #[facet(facet_generate_attrs::namespace = "Account")]
        pub enum Effect {
            Render(RenderOperation),
            #[effect(nested)]
            Profile(profile::Effect),
        }
    }

    #[derive(Facet)]
    #[repr(C)]
    pub enum Event {
        Start,
    }

    #[derive(Facet)]
    pub struct ViewModel {
        pub signed_in: bool,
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
            ViewModel { signed_in: false }
        }
    }

    #[test]
    fn core_handles_both_nested_renders_and_compiles() {
        let dir = tempfile::tempdir().expect("should create a temp dir");
        TypeRegistry::new()
            .register_app::<App>()
            .expect("should register the host app")
            .build()
            .expect("should build the registry")
            .swift(&Config::builder("App", dir.path()).build())
            .expect("swift type generation should succeed");

        let package = dir.path().join("App");
        let source = std::fs::read_to_string(package.join("Sources/App/App.swift"))
            .expect("should write a Swift module");
        assert!(
            source.contains("case .render, .account(.render), .account(.profile(.render)):"),
            "expected Core to handle both nested renders:\n{source}"
        );
        swift_build(&package);
    }
}

/// An app whose effect uses every operation of `crux_http`, `crux_kv` and
/// `crux_time`, including the deprecated enum-shaped ones. Each capability
/// crate puts its types in a namespace named after the crate, and the
/// generated code must build in every shell language.
#[cfg(feature = "facet_typegen")]
mod facet_capability_crates {
    // `#[derive(Facet)]` generates `unsafe` methods.
    #![allow(clippy::unsafe_derive_deserialize)]
    #![allow(deprecated)]

    use std::{fs, path::Path};

    use crux_core::{
        Command,
        macros::effect,
        render::RenderOperation,
        type_generation::facet::{Config, TypeRegistry},
    };
    use crux_http::protocol::HttpRequest;
    use crux_kv::{
        KeyValueOperation,
        operation::{DeleteValue, GetValue, KeyExists, ListKeys, SetValue},
    };
    use crux_time::{
        TimeRequest,
        operation::{ClearTimer, NotifyAfter, NotifyAt, NotifyEvery, Now},
    };
    use facet::Facet;

    use super::toolchain::{build, kotlinc_build, swift_build};

    #[derive(Facet)]
    #[repr(C)]
    pub enum Event {
        Start,
    }

    #[derive(Facet)]
    pub struct ViewModel {
        pub text: String,
    }

    #[effect(facet_typegen)]
    pub enum Effect {
        Render(RenderOperation),
        Http(HttpRequest),
        KvGet(GetValue),
        KvSet(SetValue),
        KvDelete(DeleteValue),
        KvExists(KeyExists),
        KvListKeys(ListKeys),
        KeyValue(KeyValueOperation),
        TimeNow(Now),
        TimeNotifyAt(NotifyAt),
        TimeNotifyAfter(NotifyAfter),
        TimeNotifyEvery(NotifyEvery),
        TimeClear(ClearTimer),
        Time(TimeRequest),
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
                text: String::new(),
            }
        }
    }

    /// The crate namespaces, as each language spells the module: the
    /// Swift target and the C# namespace segment in `UpperCamelCase`, the
    /// Kotlin package segment and the TypeScript file as the crate name.
    const NAMESPACES: [(&str, &str); 4] = [
        ("crux_core", "CruxCore"),
        ("crux_http", "CruxHttp"),
        ("crux_kv", "CruxKv"),
        ("crux_time", "CruxTime"),
    ];

    /// A capability type from each crate. The root module must not declare
    /// any of them.
    const CAPABILITY_TYPES: [&str; 4] = ["RenderOperation", "HttpRequest", "GetValue", "Instant"];

    fn read(path: &Path) -> String {
        fs::read_to_string(path).unwrap_or_else(|e| panic!("should read {}: {e}", path.display()))
    }

    fn assert_contains(source: &str, fragment: &str) {
        assert!(
            source.contains(fragment),
            "expected the generated source to contain `{fragment}`:\n{source}"
        );
    }

    fn assert_declares_no_capability_type(source: &str, declarations: &[&str]) {
        for name in CAPABILITY_TYPES {
            for declaration in declarations {
                let fragment = format!("{declaration} {name}");
                assert!(
                    !source.contains(&fragment),
                    "expected the root module not to declare `{name}`:\n{source}"
                );
            }
        }
    }

    fn generator() -> crux_core::type_generation::facet::CodeGenerator {
        TypeRegistry::new()
            .register_app::<App>()
            .expect("should register the app")
            .build()
            .expect("should build the registry")
    }

    #[test]
    fn the_generated_swift_compiles() {
        let dir = tempfile::tempdir().expect("should create a temp dir");
        generator()
            .swift(&Config::builder("App", dir.path()).build())
            .expect("swift type generation should succeed");

        let package = dir.path().join("App");
        let root = read(&package.join("Sources/App/App.swift"));
        for (_, module) in NAMESPACES {
            read(&package.join(format!("Sources/{module}/{module}.swift")));
            assert_contains(&root, &format!("import {module}\n"));
        }
        assert_declares_no_capability_type(&root, &["struct", "enum"]);

        swift_build(&package);
    }

    #[test]
    fn the_generated_kotlin_compiles() {
        let dir = tempfile::tempdir().expect("should create a temp dir");
        generator()
            .kotlin(&Config::builder("com.example.shared", dir.path()).build())
            .expect("kotlin type generation should succeed");

        let package = dir.path().join("com/example/shared");
        for (crate_name, module) in NAMESPACES {
            let source = read(&package.join(format!("{crate_name}/{module}.kt")));
            assert_contains(
                &source,
                &format!("package com.example.shared.{crate_name}\n"),
            );
        }
        assert_declares_no_capability_type(&read(&package.join("Shared.kt")), &["class", "object"]);

        kotlinc_build(dir.path());
    }

    #[test]
    fn the_generated_csharp_compiles() {
        let dir = tempfile::tempdir().expect("should create a temp dir");
        generator()
            .csharp(&Config::builder("Example.Shared", dir.path()).build())
            .expect("c# type generation should succeed");

        let package = dir.path().join("Example/Shared");
        for (crate_name, module) in NAMESPACES {
            let source = read(&package.join(format!("{crate_name}/{module}.cs")));
            assert_contains(&source, &format!("namespace Example.Shared.{module};"));
        }
        assert_declares_no_capability_type(
            &read(&package.join("Shared.cs")),
            &["record", "class", "enum"],
        );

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

        let root = read(&dir.path().join("shared_types.ts"));
        for (crate_name, module) in NAMESPACES {
            read(&dir.path().join(format!("{crate_name}.ts")));
            assert_contains(
                &root,
                &format!("import * as {module} from \"./{crate_name}\";"),
            );
        }
        assert_declares_no_capability_type(&root, &["class", "type"]);
    }
}

/// Helpers that compile generated code with the toolchain of each shell
/// language. A test skips a toolchain that is not installed, unless
/// `CRUX_REQUIRE_SHELL_TOOLCHAINS` is set.
#[cfg(feature = "facet_typegen")]
mod toolchain {
    use std::{
        fs,
        path::{Path, PathBuf},
        process::Command,
    };

    /// Whether a toolchain that this test cannot find is a failure, not a
    /// skip. Set `CRUX_REQUIRE_SHELL_TOOLCHAINS` where every toolchain is
    /// installed, so that a skip cannot hide a source that does not compile.
    fn toolchains_required() -> bool {
        std::env::var_os("CRUX_REQUIRE_SHELL_TOOLCHAINS").is_some_and(|value| !value.is_empty())
    }

    /// Reports a toolchain that the test did not find: a failure when
    /// `CRUX_REQUIRE_SHELL_TOOLCHAINS` is set, and a printed skip if not.
    fn unavailable(missing: &str, consequence: &str) {
        assert!(
            !toolchains_required(),
            "{missing}, so {consequence}. CRUX_REQUIRE_SHELL_TOOLCHAINS is set, so a missing \
             toolchain fails rather than skips: install it, or unset the variable."
        );
        println!("skipping: {missing}, so {consequence}");
    }

    /// Runs `program` in `dir` and asserts that it succeeded. A program that
    /// is not on `PATH` goes to [`unavailable`].
    pub fn build(program: &str, args: &[&std::ffi::OsStr], dir: &Path) {
        match Command::new(program).current_dir(dir).args(args).output() {
            Ok(output) => assert!(
                output.status.success(),
                "`{program}` failed:\n{}{}",
                String::from_utf8_lossy(&output.stdout),
                String::from_utf8_lossy(&output.stderr)
            ),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                unavailable(
                    &format!("`{program}` is not on PATH"),
                    "the generated code is not compiled",
                );
            }
            Err(e) => panic!("could not run `{program}`: {e}"),
        }
    }

    /// Builds a generated Swift package with `swift build`. A missing `swift`
    /// goes to [`unavailable`], as in [`build`].
    pub fn swift_build(dir: &Path) {
        build("swift", &["build"].map(std::ffi::OsStr::new), dir);
    }

    /// Compiles the generated Kotlin package directories under `dir` with
    /// `kotlinc`.
    pub fn kotlinc_build(dir: &Path) {
        let Some(coroutines) = coroutines_jar() else {
            unavailable(
                "there is no kotlinx-coroutines-core jar in KOTLINX_COROUTINES_JAR or under \
                 ~/.gradle or ~/.m2, and `kotlinc` ships only the standard library",
                "the generated Kotlin is not compiled",
            );
            return;
        };

        let mut args: Vec<std::ffi::OsString> = fs::read_dir(dir)
            .expect("should read the generated package")
            .filter_map(Result::ok)
            .map(|entry| entry.path())
            .filter(|path| path.is_dir())
            .map(PathBuf::into_os_string)
            .collect();
        args.sort();
        args.extend([
            "-classpath".into(),
            coroutines.into_os_string(),
            "-d".into(),
            dir.join("classes.jar").into_os_string(),
        ]);
        let args: Vec<&std::ffi::OsStr> = args.iter().map(std::ffi::OsString::as_os_str).collect();
        build("kotlinc", &args, dir);
    }

    /// Finds a `kotlinx-coroutines-core` jar, which the generated Kotlin
    /// imports. Gradle and Maven keep one under the home directory after a
    /// build that uses it. Set `KOTLINX_COROUTINES_JAR` to use a jar in a
    /// different location.
    fn coroutines_jar() -> Option<PathBuf> {
        if let Ok(jar) = std::env::var("KOTLINX_COROUTINES_JAR") {
            return Some(PathBuf::from(jar));
        }

        let home = PathBuf::from(std::env::var("HOME").ok()?);
        [
            home.join(
                ".gradle/caches/modules-2/files-2.1/org.jetbrains.kotlinx/kotlinx-coroutines-core-jvm",
            ),
            home.join(".m2/repository/org/jetbrains/kotlinx/kotlinx-coroutines-core-jvm"),
        ]
        .iter()
        .find_map(|root| find_jar(root, 4))
    }

    /// The first jar under `dir`, no deeper than `depth`, without the
    /// `-sources` jars.
    fn find_jar(dir: &Path, depth: usize) -> Option<PathBuf> {
        if depth == 0 {
            return None;
        }

        let mut entries: Vec<_> = fs::read_dir(dir)
            .ok()?
            .filter_map(Result::ok)
            .map(|entry| entry.path())
            .collect();
        entries.sort();

        entries.iter().find_map(|path| {
            let name = path.file_name()?.to_str()?;
            if path.is_dir() {
                find_jar(path, depth - 1)
            } else {
                let jar = path
                    .extension()
                    .is_some_and(|extension| extension.eq_ignore_ascii_case("jar"));
                (jar && !name.ends_with("-sources.jar")).then(|| path.clone())
            }
        })
    }
}

/// SPIKE: nested effects. A child effect in the same namespace as its host.
/// Both FFI enums are called `Effect` in the registry.
#[cfg(feature = "facet_typegen")]
mod facet_nested_effect_in_the_same_namespace {
    #![allow(clippy::unsafe_derive_deserialize)]

    use crux_core::{
        Command, macros::effect, render::RenderOperation, type_generation::facet::TypeRegistry,
    };
    use facet::Facet;

    mod child {
        use crux_core::macros::effect;
        use crux_http::protocol::HttpRequest;

        #[effect(facet_typegen)]
        pub enum Effect {
            Http(HttpRequest),
        }
    }

    #[derive(Facet)]
    #[repr(C)]
    pub enum Event {
        Start,
    }

    #[derive(Facet)]
    pub struct ViewModel;

    #[effect(facet_typegen)]
    pub enum Effect {
        Render(RenderOperation),
        #[effect(nested)]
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

    /// The registry rejects the second `Effect` in ROOT, so a nested effect
    /// needs a namespace of its own.
    #[test]
    fn is_rejected() {
        let mut registry = TypeRegistry::new();
        let Err(error) = registry.register_app::<App>() else {
            panic!("expected the registry to reject two `Effect` enums in ROOT");
        };
        assert!(
            error
                .to_string()
                .contains(r#"two types generate as "Effect" in namespace "ROOT""#),
            "unexpected error: {error}"
        );
    }
}
