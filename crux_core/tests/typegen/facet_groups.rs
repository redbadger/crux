use std::{fs, marker::PhantomData, path::Path};

use crux_core::{
    Command, EffectFFI,
    macros::effect,
    render::RenderOperation,
    type_generation::facet::{CodeGenerator, Config, Export, TypeGenError, TypeRegistry},
};

use super::{
    facet_clash_test::{assert_rejected_by, name_errors},
    facet_shared::{Event, Get, Legacy, Probe, Publish, Subscribe, ViewModel},
    toolchain::{build, kotlinc_build, swift_build},
};

#[effect(facet_typegen)]
pub enum Effect {
    Render(RenderOperation),
    #[typegen(group = "Store")]
    Get(Get),
    #[typegen(group = "Network")]
    Publish(Publish),
    #[typegen(group = "Store")]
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

fn generator() -> CodeGenerator {
    TypeRegistry::new()
        .register_app::<App>()
        .expect("should register the app")
        .build()
        .expect("should build the registry")
}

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
            "public protocol StoreHandler: Sendable {",
            "public protocol NetworkHandler: Sendable {",
            "public protocol EffectHandler: Sendable, StoreHandler, NetworkHandler {",
            "    func probe(_ operation: Kit.Probe) async -> Kit.Presence",
            "public protocol GroupedEffectHandler: EffectHandler {",
            "    var store: any StoreHandler { get }",
            "extension GroupedEffectHandler {",
            "self.network.publish(operation)",
            "public struct EffectDispatcher: Sendable {",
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
            "interface StoreHandler {",
            "interface EffectHandler : StoreHandler, NetworkHandler {",
            "suspend fun probe(operation: com.example.shared.Kit.Probe): com.example.shared.Kit.Presence",
            " * ) : EffectHandler, StoreHandler by store, NetworkHandler by network {",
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
            "public interface IStoreHandler",
            "public interface IEffectHandler : IStoreHandler, INetworkHandler",
            "public interface IGroupedEffectHandler : IEffectHandler",
            "    IStoreHandler Store { get; }",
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
            "export interface StoreHandler {",
            "export interface EffectHandler extends StoreHandler, NetworkHandler {",
            "export function groupedEffectHandler(",
            "    groups: { store: StoreHandler; network: NetworkHandler },",
            "    ungrouped: Pick<EffectHandler, \"render\" | \"probe\" | \"legacy\">,",
        ],
    );

    assert!(
        dir.path().join("shared_types.d.ts").exists(),
        "tsc should have emitted declarations, so the generated module compiles"
    );
}

// -----------------------------------------------------------------------
// Compiling the generated code with a shell that uses it
// -----------------------------------------------------------------------

/// An app whose group names test the edge cases: `Get` has the name of
/// its own method, and the parameters `default`, `object` and `in` are
/// keywords in at least one shell language.
mod keywords {
    use super::{Event, Get, Legacy, Probe, Publish, RenderOperation, Subscribe, ViewModel};
    use crux_core::{Command, macros::effect};

    #[effect(facet_typegen)]
    pub enum Effect {
        Render(RenderOperation),
        #[typegen(group = "Get")]
        Get(Get),
        #[typegen(group = "Default")]
        Publish(Publish),
        #[typegen(group = "Default")]
        Subscribe(Subscribe),
        #[typegen(group = "Object")]
        Probe(Probe),
        #[typegen(group = "In")]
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
}

fn keywords_generator() -> CodeGenerator {
    TypeRegistry::new()
        .register_app::<keywords::App>()
        .expect("should register the app")
        .build()
        .expect("should build the registry")
}

/// A Swift type that implements all of `EffectHandler`. Both apps carry
/// the same operations, so the same type serves both.
const SWIFT_EVERYTHING: &str = r"import Kit

@available(macOS 10.15, iOS 13.0, tvOS 13.0, watchOS 6.0, *)
struct Everything: EffectHandler {
    func get(_ operation: Get) async -> GetResult { fatalError() }
    func publish(_ operation: Publish) {}
    func subscribe(_ operation: Subscribe, into sink: EffectSink<Message>) {}
    func probe(_ operation: Probe) async -> Presence { fatalError() }
    func legacy(_ operation: Legacy, requestId: UInt32, resolve: @escaping @Sendable ([UInt8]) -> Void) {}
}
";

/// A shell that implements all of `EffectHandler` in one type, and one
/// that conforms to `GroupedEffectHandler` with a fake for one group and
/// implements the methods in no group itself. Both must compile.
#[test]
fn the_generated_swift_compiles_with_a_shell() {
    let dir = tempfile::tempdir().expect("should create a temp dir");
    generator()
        .swift(&Config::builder("App", dir.path()).build())
        .expect("swift type generation should succeed");
    let package = dir.path().join("App");
    let shell = SWIFT_EVERYTHING.to_string()
        + r"
@available(macOS 10.15, iOS 13.0, tvOS 13.0, watchOS 6.0, *)
struct FakeStore: StoreHandler {
    func get(_ operation: Get) async -> GetResult { fatalError() }
    func subscribe(_ operation: Subscribe, into sink: EffectSink<Message>) {}
}

@available(macOS 10.15, iOS 13.0, tvOS 13.0, watchOS 6.0, *)
struct AppHandler: GroupedEffectHandler {
    let store: any StoreHandler
    let network: any NetworkHandler

    func probe(_ operation: Probe) async -> Presence { fatalError() }
    func legacy(_ operation: Legacy, requestId: UInt32, resolve: @escaping @Sendable ([UInt8]) -> Void) {}
}

@available(macOS 10.15, iOS 13.0, tvOS 13.0, watchOS 6.0, *)
func handlers() -> [any EffectHandler] {
    let all = Everything()
    return [all, AppHandler(store: FakeStore(), network: all)]
}
";
    fs::write(package.join("Sources/App/Shell.swift"), shell).expect("should write the shell");

    swift_build(&package);
}

/// Every variant is in a group, so the handler type has only the
/// properties. `get` has the name of a method of `EffectHandler`.
#[test]
fn the_generated_swift_compiles_with_keyword_groups() {
    let dir = tempfile::tempdir().expect("should create a temp dir");
    keywords_generator()
        .swift(&Config::builder("App", dir.path()).build())
        .expect("swift type generation should succeed");
    let package = dir.path().join("App");
    let shell = SWIFT_EVERYTHING.to_string()
        + r"
@available(macOS 10.15, iOS 13.0, tvOS 13.0, watchOS 6.0, *)
struct AllGrouped: GroupedEffectHandler {
    let get: any GetHandler
    let `default`: any DefaultHandler
    let object: any ObjectHandler
    let `in`: any InHandler
}

@available(macOS 10.15, iOS 13.0, tvOS 13.0, watchOS 6.0, *)
func handlers() -> [any EffectHandler] {
    let all = Everything()
    return [all, AllGrouped(get: all, default: all, object: all, in: all)]
}
";
    fs::write(package.join("Sources/App/Shell.swift"), shell).expect("should write the shell");

    swift_build(&package);
}

const KOTLIN_EVERYTHING: &str = r"package shell

import com.example.shared.*
import com.example.shared.Kit.Presence
import com.example.shared.Kit.Probe

class Everything : EffectHandler {
    override suspend fun get(operation: Get): GetResult = TODO()
    override fun publish(operation: Publish) {}
    override fun subscribe(operation: Subscribe, sink: EffectSink<Message>) {}
    override suspend fun probe(operation: Probe): Presence = TODO()
    override fun legacy(operation: Legacy, requestId: UInt, resolve: (ByteArray) -> Unit) {}
}
";

/// Writes `source` into a package directory of its own, which
/// `kotlinc_build` compiles together with the generated packages.
pub fn write_kotlin_shell(dir: &Path, source: &str) {
    let shell = dir.join("shell");
    fs::create_dir_all(&shell).expect("should create the shell package");
    fs::write(shell.join("Shell.kt"), source).expect("should write the shell");
}

#[test]
fn the_generated_kotlin_compiles_with_a_shell() {
    let dir = tempfile::tempdir().expect("should create a temp dir");
    generator()
        .kotlin(&Config::builder("com.example.shared", dir.path()).build())
        .expect("kotlin type generation should succeed");
    let shell = KOTLIN_EVERYTHING.to_string()
        + r"
class FakeStore : StoreHandler {
    override suspend fun get(operation: Get): GetResult = TODO()
    override fun subscribe(operation: Subscribe, sink: EffectSink<Message>) {}
}

class AppHandler(
    store: StoreHandler,
    network: NetworkHandler,
) : EffectHandler, StoreHandler by store, NetworkHandler by network {
    override suspend fun probe(operation: Probe): Presence = TODO()
    override fun legacy(operation: Legacy, requestId: UInt, resolve: (ByteArray) -> Unit) {}
}

fun handlers(): List<EffectHandler> {
    val all = Everything()
    return listOf(all, AppHandler(store = FakeStore(), network = all))
}
";
    write_kotlin_shell(dir.path(), &shell);

    kotlinc_build(dir.path());
}

#[test]
fn the_generated_kotlin_compiles_with_keyword_groups() {
    let dir = tempfile::tempdir().expect("should create a temp dir");
    keywords_generator()
        .kotlin(&Config::builder("com.example.shared", dir.path()).build())
        .expect("kotlin type generation should succeed");
    let shell = KOTLIN_EVERYTHING.to_string()
        + r"
class AllGrouped(
    get: GetHandler,
    default: DefaultHandler,
    `object`: ObjectHandler,
    `in`: InHandler,
) : EffectHandler, GetHandler by get, DefaultHandler by default, ObjectHandler by `object`, InHandler by `in`

fun handlers(): List<EffectHandler> {
    val all = Everything()
    return listOf(all, AllGrouped(get = all, default = all, `object` = all, `in` = all))
}
";
    write_kotlin_shell(dir.path(), &shell);

    kotlinc_build(dir.path());
}

const TYPESCRIPT_EVERYTHING: &str = r#"import {
  EffectHandler,
  EffectSink,
  Get,
  GetResult,
  groupedEffectHandler,
  Legacy,
  Message,
  Publish,
  Subscribe,
} from "./shared_types";
import { Presence, Probe } from "./Kit";

class Everything implements EffectHandler {
  get(_operation: Get): Promise<GetResult> {
    throw new Error("not called");
  }
  publish(_operation: Publish): void {}
  subscribe(_operation: Subscribe, _sink: EffectSink<Message>): void {}
  probe(_operation: Probe): Promise<Presence> {
    throw new Error("not called");
  }
  legacy(_operation: Legacy, _requestId: number, _resolve: (bytes: Uint8Array) => void): void {}
}

const all = new Everything();
"#;

/// Writes `shell` into the generated package at `dir`, and runs `tsc` again.
///
/// `typescript()` replaces the whole output directory, so the shell cannot be
/// there before. `tsc` checks every `.ts` file in the package.
pub fn type_check_with_shell(dir: &Path, shell: &str) {
    fs::write(dir.join("shell.ts"), shell).expect("should write the shell");
    build(
        "pnpm",
        &["exec", "tsc", "--build"].map(std::ffi::OsStr::new),
        dir,
    );
}

#[test]
fn the_generated_typescript_type_checks_with_a_shell() {
    let dir = tempfile::tempdir().expect("should create a temp dir");
    let shell = TYPESCRIPT_EVERYTHING.replace(
        "} from \"./shared_types\";",
        "  StoreHandler,\n} from \"./shared_types\";\nimport { RenderOperation } from \"./crux_core\";",
    ) + r"
class FakeStore implements StoreHandler {
  get(_operation: Get): Promise<GetResult> {
    throw new Error('not called');
  }
  subscribe(_operation: Subscribe, _sink: EffectSink<Message>): void {}
}

class AppLocation {
  renders = 0;
  probe(_operation: Probe): Promise<Presence> {
    throw new Error('not called');
  }
  legacy(_operation: Legacy, _requestId: number, _resolve: (bytes: Uint8Array) => void): void {}
  render(_operation: RenderOperation): void {
    this.renders += 1;
  }
}

export const handlers: EffectHandler[] = [
  all,
  groupedEffectHandler({ store: new FakeStore(), network: all }, new AppLocation()),
];

// `render` is on the prototype of `AppLocation`, and it uses `this`.
export function check(): void {
  const location = new AppLocation();
  const handler = groupedEffectHandler({ store: new FakeStore(), network: all }, location);
  handler.render?.(new RenderOperation());
  if (location.renders !== 1) {
    throw new Error(`render was forwarded ${location.renders} times, not once`);
  }
}
";
    generator()
        .typescript(&Config::builder("shared_types", dir.path()).build())
        .expect("tsc should type-check the generated module");
    type_check_with_shell(dir.path(), &shell);

    // `tsc` emits `shell.js` next to `shell.ts`, so the forwarding can
    // also be checked when the code runs.
    build(
        "node",
        &["-e", "require('./shell.js').check()"].map(std::ffi::OsStr::new),
        dir.path(),
    );
}

#[test]
fn the_generated_typescript_type_checks_with_keyword_groups() {
    let dir = tempfile::tempdir().expect("should create a temp dir");
    let shell = TYPESCRIPT_EVERYTHING.to_string()
        + r"
// Every variant except `Render` is in a group, so the second argument is
// optional, and it can have only `render`.
export const handlers: EffectHandler[] = [
  all,
  groupedEffectHandler({ get: all, default: all, object: all, in: all }),
  groupedEffectHandler({ get: all, default: all, object: all, in: all }, { render() {} }),
];
";
    keywords_generator()
        .typescript(&Config::builder("shared_types", dir.path()).build())
        .expect("tsc should type-check the generated module");
    type_check_with_shell(dir.path(), &shell);
}

const CSHARP_EVERYTHING: &str = r"using System;
using System.Threading.Tasks;
using Example.Shared;
using Example.Shared.Kit;

namespace Shell;

public sealed class Everything : IEffectHandler
{
    public Task<GetResult> Get(Example.Shared.Get operation) => throw new NotImplementedException();
    public void Publish(Example.Shared.Publish operation) { }
    public void Subscribe(Example.Shared.Subscribe operation, IEffectSink<Message> sink) { }
    public Task<Presence> Probe(Probe operation) => throw new NotImplementedException();
    public void Legacy(Example.Shared.Legacy operation, uint requestId, Action<byte[]> resolve) { }
}
";

pub fn dotnet_build(dir: &Path) {
    build(
        "dotnet",
        &["build", "--nologo"].map(std::ffi::OsStr::new),
        dir,
    );
}

#[test]
fn the_generated_csharp_compiles_with_a_shell() {
    let dir = tempfile::tempdir().expect("should create a temp dir");
    generator()
        .csharp(&Config::builder("Example.Shared", dir.path()).build())
        .expect("c# type generation should succeed");
    let shell = CSHARP_EVERYTHING.to_string()
        + r"
public sealed class FakeStore : IStoreHandler
{
    public Task<GetResult> Get(Example.Shared.Get operation) => throw new NotImplementedException();
    public void Subscribe(Example.Shared.Subscribe operation, IEffectSink<Message> sink) { }
}

public sealed class AppHandler : IGroupedEffectHandler
{
    public AppHandler(IStoreHandler store, INetworkHandler network)
    {
        Store = store;
        Network = network;
    }

    public IStoreHandler Store { get; }
    public INetworkHandler Network { get; }

    public Task<Presence> Probe(Probe operation) => throw new NotImplementedException();
    public void Legacy(Example.Shared.Legacy operation, uint requestId, Action<byte[]> resolve) { }
}

public static class Handlers
{
    public static IEffectHandler[] Make()
    {
        var all = new Everything();
        return [all, new AppHandler(new FakeStore(), all)];
    }
}
";
    fs::write(dir.path().join("Shell.cs"), shell).expect("should write the shell");

    dotnet_build(dir.path());
}

#[test]
fn the_generated_csharp_compiles_with_keyword_groups() {
    let dir = tempfile::tempdir().expect("should create a temp dir");
    keywords_generator()
        .csharp(&Config::builder("Example.Shared", dir.path()).build())
        .expect("c# type generation should succeed");
    let shell = CSHARP_EVERYTHING.to_string()
        + r"
public sealed class AllGrouped : IGroupedEffectHandler
{
    public AllGrouped(IGetHandler get, IDefaultHandler @default, IObjectHandler @object, IInHandler @in)
    {
        Get = get;
        Default = @default;
        Object = @object;
        In = @in;
    }

    public IGetHandler Get { get; }
    public IDefaultHandler Default { get; }
    public IObjectHandler Object { get; }
    public IInHandler In { get; }
}

public static class Handlers
{
    public static IEffectHandler[] Make()
    {
        var all = new Everything();
        return [all, new AllGrouped(all, all, all, all)];
    }
}
";
    fs::write(dir.path().join("Shell.cs"), shell).expect("should write the shell");

    dotnet_build(dir.path());
}

/// An app whose effect is `E`. Type generation needs an app for each effect.
struct AppOf<E>(PhantomData<E>);

impl<E> Default for AppOf<E> {
    fn default() -> Self {
        Self(PhantomData)
    }
}

impl<E: crux_core::Effect + Unpin> crux_core::App for AppOf<E> {
    type Event = Event;
    type Model = ();
    type ViewModel = ViewModel;
    type Effect = E;

    fn update(&self, _event: Event, _model: &mut Self::Model) -> Command<E, Event> {
        Command::done()
    }

    fn view(&self, _model: &Self::Model) -> Self::ViewModel {
        ViewModel
    }
}

/// Registers an app whose effect is `E`, and returns the result of `build`.
fn build_with<E>() -> Result<CodeGenerator, TypeGenError>
where
    E: crux_core::Effect + Unpin + Export + EffectFFI,
    E::Ffi: for<'a> facet::Facet<'a>,
{
    TypeRegistry::new()
        .register_app::<AppOf<E>>()
        .expect("should register the app")
        .build()
}

/// Registers an app whose effect is `E`, and returns the error that `build`
/// gives.
fn build_error<E>() -> String
where
    E: crux_core::Effect + Unpin + Export + EffectFFI,
    E::Ffi: for<'a> facet::Facet<'a>,
{
    let Err(TypeGenError::Generation(message)) = build_with::<E>() else {
        panic!("expected a generation error");
    };
    message
}

mod effect_group {
    use super::{Get, RenderOperation, effect};

    #[effect(facet_typegen)]
    pub enum Effect {
        Render(RenderOperation),
        #[typegen(group = "Effect")]
        Get(Get),
    }
}

mod grouped_effect_group {
    use super::{Get, RenderOperation, effect};

    #[effect(facet_typegen)]
    pub enum Effect {
        Render(RenderOperation),
        #[typegen(group = "GroupedEffect")]
        Get(Get),
    }
}

mod ungrouped_group {
    use super::{Get, RenderOperation, effect};

    #[effect(facet_typegen)]
    pub enum Effect {
        Render(RenderOperation),
        #[typegen(group = "Ungrouped")]
        Get(Get),
    }
}

mod ungrouped_variant_group {
    use super::{Get, Probe, RenderOperation, effect};

    #[effect(facet_typegen)]
    pub enum Effect {
        Render(RenderOperation),
        #[typegen(group = "Probe")]
        Get(Get),
        Probe(Probe),
    }
}

/// The variant `Probe` has the name of the group `Check` after its rename.
mod renamed_to_group {
    use super::{Get, Probe, RenderOperation, effect};

    #[effect(facet_typegen)]
    pub enum Effect {
        Render(RenderOperation),
        #[typegen(group = "Check")]
        Get(Get),
        #[facet(rename = "Check")]
        Probe(Probe),
    }
}

/// The variant `Probe` has the name of the group only before its rename.
mod renamed_from_group {
    use super::{Get, Probe, RenderOperation, effect};

    #[effect(facet_typegen)]
    pub enum Effect {
        Render(RenderOperation),
        #[typegen(group = "Probe")]
        Get(Get),
        #[facet(rename = "Check")]
        Probe(Probe),
    }
}

mod own_variant_group {
    use super::{Get, Probe, RenderOperation, effect};

    #[effect(facet_typegen)]
    pub enum Effect {
        Render(RenderOperation),
        #[typegen(group = "Get")]
        Get(Get),
        Probe(Probe),
    }
}

mod render_group {
    use super::{Get, RenderOperation, effect};

    #[effect(facet_typegen)]
    pub enum Effect {
        #[typegen(group = "View")]
        Render(RenderOperation),
        Get(Get),
    }
}

/// A group called `Effect` gives a second `EffectHandler`.
#[test]
fn a_group_cannot_generate_effect_handler() {
    let generator = build_with::<effect_group::Effect>().expect("should build the registry");
    assert_rejected_by(
        &generator,
        &["swift", "kotlin", "csharp", "typescript"],
        "EffectHandler`, which `EffectHandlerPlugin` declares for the effect group `Effect`",
    );
}

/// Only Swift and C# have a type for the grouped handler.
#[test]
fn a_group_cannot_generate_grouped_effect_handler() {
    let generator =
        build_with::<grouped_effect_group::Effect>().expect("should build the registry");
    assert_rejected_by(
        &generator,
        &["swift", "csharp"],
        "GroupedEffectHandler`, which `EffectHandlerPlugin` declares for the effect group \
         `GroupedEffect`",
    );
}

/// In C#, the property of the group and the method of the variant would
/// have the same name.
#[test]
fn a_csharp_group_cannot_have_the_name_of_a_variant_in_no_group() {
    let generator =
        build_with::<ungrouped_variant_group::Effect>().expect("should build the registry");
    assert_rejected_by(
        &generator,
        &["csharp"],
        "C#: effect group `Probe` has the same name as the variant `Probe` of effect `Effect`, \
         which is in no group. The property of the group and the method of the variant would \
         have the same name. Choose a different group name.",
    );

    let dir = tempfile::tempdir().expect("should create a temp dir");
    generator
        .without_effect_handlers()
        .csharp(&Config::builder("Shared", dir.path()).build())
        .expect("the property and the method are not generated without the handler API");
}

/// The C# method takes its name from the registry name of the variant, after a
/// rename.
#[test]
fn a_csharp_group_cannot_have_the_new_name_of_a_renamed_variant() {
    let dir = tempfile::tempdir().expect("should create a temp dir");
    let config = Config::builder("Shared", dir.path()).build();

    let Err(TypeGenError::Generation(message)) = build_with::<renamed_to_group::Effect>()
        .expect("should build the registry")
        .csharp(&config)
    else {
        panic!("expected a generation error");
    };
    assert!(
        message.contains("has the same name as the variant `Check` of effect `Effect`"),
        "unexpected message: {message}"
    );

    build_with::<renamed_from_group::Effect>()
        .expect("should build the registry")
        .csharp(&config)
        .expect("the method is called `Check`, so the group can be called `Probe`");
}

/// `IGroupedEffectHandler` implements the methods of a group, so a group
/// can have the name of one of its own variants.
#[test]
fn a_csharp_group_can_have_the_name_of_its_own_variant() {
    let dir = tempfile::tempdir().expect("should create a temp dir");
    build_with::<own_variant_group::Effect>()
        .expect("should build the registry")
        .csharp(&Config::builder("Shared", dir.path()).build())
        .expect("the group `Get` can contain the variant `Get`");
}

/// The generated API has no handler for the variants in no group, so
/// `Ungrouped` is a group name like any other.
#[test]
fn a_group_can_be_called_ungrouped() {
    build_with::<ungrouped_group::Effect>().expect("should accept the group `Ungrouped`");
}

#[test]
fn the_render_variant_cannot_be_in_a_group() {
    let message = build_error::<render_group::Effect>();
    assert!(
        message.contains("variant `Render` of effect `Effect` carries the render operation"),
        "unexpected message: {message}"
    );
}

#[allow(clippy::unsafe_derive_deserialize)]
#[derive(facet::Facet)]
pub struct StoreHandler {
    pub whoops: String,
}

#[allow(clippy::unsafe_derive_deserialize)]
#[derive(facet::Facet)]
pub struct GroupedEffectHandler {
    pub whoops: String,
}

#[allow(clippy::unsafe_derive_deserialize)]
#[derive(facet::Facet)]
pub struct IGroupedEffectHandler {
    pub whoops: String,
}

/// The result of `build` for the app with groups and the type `T`.
fn app_with<T: for<'a> facet::Facet<'a>>() -> Result<CodeGenerator, TypeGenError> {
    TypeRegistry::new()
        .register_app::<App>()
        .expect("should register the app")
        .register_type::<T>()
        .expect("should register the clashing type")
        .build()
}

/// In C#, the name is `IStoreHandler`.
#[test]
fn a_type_cannot_have_the_name_of_a_group_handler() {
    assert_rejected_by(
        &app_with::<StoreHandler>().expect("should build the registry"),
        &["swift", "kotlin", "typescript"],
        "has the same name as `StoreHandler`, which `EffectHandlerPlugin` declares",
    );
}

/// `GroupedEffectHandler` (Swift) and `IGroupedEffectHandler` (C#) are
/// generated only when the effect has groups.
#[test]
fn a_type_cannot_be_called_grouped_effect_handler_when_the_effect_has_groups() {
    assert_rejected_by(
        &app_with::<GroupedEffectHandler>().expect("should build the registry"),
        &["swift"],
        "has the same name as `GroupedEffectHandler`, which `EffectHandlerPlugin` declares",
    );
    assert_rejected_by(
        &app_with::<IGroupedEffectHandler>().expect("should build the registry"),
        &["csharp"],
        "has the same name as `IGroupedEffectHandler`, which `EffectHandlerPlugin` declares",
    );

    let without_groups = TypeRegistry::new()
        .register_app::<super::facet_shared::App>()
        .expect("should register the app without groups")
        .register_type::<GroupedEffectHandler>()
        .expect("should register the type")
        .register_type::<IGroupedEffectHandler>()
        .expect("should register the type")
        .build()
        .expect("should build the registry");
    assert_eq!(name_errors(&without_groups), vec![]);
}

#[allow(clippy::unsafe_derive_deserialize)]
#[derive(facet::Facet)]
pub struct Pick {
    pub whoops: String,
}

/// In TypeScript, the signature of `groupedEffectHandler` uses the utility
/// type `Pick`, which a shared type with the same name would hide.
#[test]
fn a_typescript_type_cannot_be_called_pick_when_the_effect_has_groups() {
    let generator = app_with::<Pick>().expect("should build the registry");
    assert_rejected_by(
        &generator,
        &["typescript"],
        "TypeScript: type `Pick` is in the module of effect `Effect`, which has groups. The \
         generated `groupedEffectHandler` uses the utility type `Pick`, which the type would \
         hide. Rename the type with `#[facet(rename = \"...\")]`.",
    );

    let dir = tempfile::tempdir().expect("should create a temp dir");
    generator
        .without_effect_handlers()
        .typescript(&Config::builder("Shared", dir.path()).build())
        .expect("`groupedEffectHandler` is not generated without the handler API");

    let dir = tempfile::tempdir().expect("should create a temp dir");
    TypeRegistry::new()
        .register_app::<super::facet_shared::App>()
        .expect("should register the app without groups")
        .register_type::<Pick>()
        .expect("should register the type")
        .build()
        .expect("should build the registry")
        .typescript(&Config::builder("Shared", dir.path()).build())
        .expect("an app without groups can have a type with this name");
}
