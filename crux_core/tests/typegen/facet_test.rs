use std::{fs, path::Path};

use crux_core::{
    OperationKind,
    type_generation::facet::{
        BoltFfi, Config, DEFAULT_BOLTFFI_RUNTIME_VERSION, DEFAULT_TYPESCRIPT_VERSION, Export,
        ExternalPackage, Format, PackageLocation, TypeGenError, TypeRegistry,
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
            "legacy(operation: Legacy, requestId: uint32, resolve: (bytes: Uint8Array) => void): void;",
            "export class EffectDispatcher {",
            "public dispatch(request: { readonly id: uint32; readonly effect: Effect }): void;",
            "public dispatch(effect: Effect, id: uint32): void;",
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

/// Writes each of `files` under `dir`, runs `generate`, and asserts which of
/// them are still there.
fn assert_run_removes(dir: &Path, removed: &[&str], kept: &[&str], generate: impl FnOnce()) {
    for file in removed.iter().chain(kept) {
        let path = dir.join(file);
        fs::create_dir_all(path.parent().expect("should have a parent"))
            .expect("should create the folder");
        fs::write(path, "not a source file").expect("should write the file");
    }
    generate();
    for file in removed {
        assert!(!dir.join(file).exists(), "{file} should be removed");
    }
    for file in kept {
        assert!(dir.join(file).exists(), "{file} should stay");
    }
}

#[test]
fn a_swift_run_removes_the_files_of_an_earlier_run() {
    let dir = tempfile::tempdir().expect("should create a temp dir");
    assert_run_removes(
        dir.path(),
        &[
            "App/Sources/App/FfiBridge.swift",
            "App/Sources/Old/Old.swift",
        ],
        &["Shared/Package.swift"],
        || {
            generator()
                .swift(&Config::builder("App", dir.path()).build())
                .expect("swift type generation should succeed");
        },
    );
    assert!(dir.path().join("App/Sources/App/App.swift").exists());
}

#[test]
fn a_kotlin_run_removes_the_files_of_an_earlier_run() {
    let dir = tempfile::tempdir().expect("should create a temp dir");
    assert_run_removes(
        dir.path(),
        &["com/example/shared/Old.kt", "com/novi/serde/Old.kt"],
        &["com/example/other/Other.kt"],
        || {
            generator()
                .kotlin(&Config::builder("com.example.shared", dir.path()).build())
                .expect("kotlin type generation should succeed");
        },
    );
    assert!(dir.path().join("com/novi/serde/Serializer.kt").exists());
}

#[test]
fn a_csharp_run_removes_the_files_of_an_earlier_run() {
    let dir = tempfile::tempdir().expect("should create a temp dir");
    assert_run_removes(
        dir.path(),
        &["Example/Shared/Old.cs", "Facet/Runtime/Serde/Old.cs"],
        &["Example/Other/Other.cs"],
        || {
            generator()
                .csharp(&Config::builder("Example.Shared", dir.path()).build())
                .expect("c# type generation should succeed");
        },
    );
    assert!(dir.path().join("Facet/Runtime/Serde/Unit.cs").exists());
}

/// `tsc` compiles every module in the folder, so this run also fails if
/// `old.ts` stays.
#[test]
fn a_typescript_run_removes_the_files_of_an_earlier_run() {
    let dir = tempfile::tempdir().expect("should create a temp dir");
    let generate = || {
        generator()
            .typescript(&Config::builder("shared_types", dir.path().join("types")).build())
            .expect("typescript type generation should succeed");
    };
    generate();
    assert_run_removes(
        dir.path(),
        &["types/old.ts", "types/serde/old.ts"],
        &["pkg/package.json"],
        generate,
    );
}

/// The output directory can be wrong, for example the folder of the shell. A
/// run must not delete the files in it.
#[test]
fn a_typescript_run_keeps_a_folder_that_is_not_its_own() {
    for manifest in [None, Some(r#"{ "name": "my-shell" }"#), Some("not json")] {
        let dir = tempfile::tempdir().expect("should create a temp dir");
        if let Some(manifest) = manifest {
            fs::write(dir.path().join("package.json"), manifest)
                .expect("should write the manifest");
        }
        assert_run_removes(dir.path(), &[], &["src/page.tsx"], || {
            let error = generator()
                .typescript(&Config::builder("shared_types", dir.path()).build())
                .expect_err("should not replace the folder");
            let TypeGenError::Generation(message) = error else {
                panic!("expected `Generation`, got {error:?}");
            };
            assert!(
                message.contains(&dir.path().display().to_string()),
                "{message}"
            );
        });
        assert_eq!(
            fs::read_to_string(dir.path().join("package.json"))
                .ok()
                .as_deref(),
            manifest
        );
        assert!(!dir.path().join("app.ts").exists());
    }
}

/// A run that takes the runtime from an external package does not write it, so
/// a runtime that is there is not its own.
#[test]
fn a_run_with_an_external_runtime_leaves_the_runtime_folder() {
    let external = || ExternalPackage {
        for_namespace: "serde".to_string(),
        location: PackageLocation::Path("../serde".to_string()),
        module_name: None,
        version: None,
    };
    let dir = tempfile::tempdir().expect("should create a temp dir");
    assert_run_removes(
        dir.path(),
        &[],
        &["com/novi/serde/Other.kt", "Facet/Runtime/Serde/Other.cs"],
        || {
            generator()
                .kotlin(
                    &Config::builder("com.example.shared", dir.path())
                        .reference(external())
                        .build(),
                )
                .expect("kotlin type generation should succeed");
            generator()
                .csharp(
                    &Config::builder("Example.Shared", dir.path())
                        .reference(external())
                        .build(),
                )
                .expect("c# type generation should succeed");
        },
    );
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
    // Without `BoltFfi`, the package does not depend on the runtime.
    assert!(json.get("dependencies").is_none());
}

/// An empty runtime version would make `pnpm install` take any runtime, so
/// type generation rejects it before it writes anything.
#[test]
fn an_empty_boltffi_runtime_version_is_rejected() {
    let dir = tempfile::tempdir().expect("should create a temp dir");
    let error = generator()
        .boltffi(
            BoltFfi::new()
                .typescript("shared", PackageLocation::Path("../pkg".into()))
                .typescript_runtime(" "),
        )
        .typescript(&Config::builder("shared_types", dir.path()).build())
        .expect_err("should reject the empty version");

    let TypeGenError::Generation(message) = error else {
        panic!("expected a generation error, got {error:?}");
    };
    assert!(
        message.contains("@boltffi/runtime"),
        "unexpected message: {message}"
    );
    assert!(!dir.path().join("package.json").exists());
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

/// Writes a stub of the `shared` package that `boltffi pack wasm` makes, with
/// `declarations` as its types.
fn write_stub_wasm_package(pkg: &Path, declarations: &str) {
    fs::create_dir_all(pkg).expect("should create the stub package");
    fs::write(
        pkg.join("package.json"),
        r#"{ "name": "shared", "version": "0.1.0", "main": "./shared.js", "types": "./shared.d.ts" }"#,
    )
    .expect("should write the stub manifest");
    fs::write(pkg.join("shared.js"), "module.exports = {};\n")
        .expect("should write the stub module");
    fs::write(pkg.join("shared.d.ts"), declarations).expect("should write the stub declarations");
}

/// A package `tsc` rejects fails generation, rather than surfacing only in
/// the shell's build. The generated module uses `CoreFfi` from the `BoltFFI`
/// package, so a package without it is enough.
#[test]
fn typescript_fails_when_tsc_rejects_the_package() {
    let dir = tempfile::tempdir().expect("should create a temp dir");
    write_stub_wasm_package(&dir.path().join("pkg"), "export {};\n");

    let error = generator()
        .boltffi(BoltFfi::new().typescript("shared", PackageLocation::Path("../pkg".into())))
        .typescript(&Config::builder("shared_types", dir.path().join("types")).build())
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
    write_stub_wasm_package(
        &dir.path().join("pkg"),
        "export declare class CoreFfi {\n\
             \x20 static new(): CoreFfi;\n\
             \x20 update(event: Uint8Array): Uint8Array;\n\
             \x20 resolve(id: number, output: Uint8Array): Uint8Array;\n\
             \x20 view(): Uint8Array;\n\
             }\n",
    );

    let types = dir.path().join("types");
    generator()
        .boltffi(BoltFfi::new().typescript("shared", PackageLocation::Path("../pkg".into())))
        .typescript(&Config::builder("shared_types", &types).build())
        .expect("tsc should type-check the generated module");

    let manifest =
        fs::read_to_string(types.join("package.json")).expect("should write a package.json");
    let json: serde_json::Value =
        serde_json::from_str(&manifest).expect("package.json should be valid JSON");
    assert_eq!(json["dependencies"]["shared"], "file:../pkg");
    assert_eq!(
        json["dependencies"]["@boltffi/runtime"], DEFAULT_BOLTFFI_RUNTIME_VERSION,
        "the runtime should be a direct dependency at the exact version"
    );
    assert!(
        types
            .join("node_modules/@boltffi/runtime/package.json")
            .exists(),
        "pnpm should install the runtime"
    );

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
