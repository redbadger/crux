use std::fs;

use crux_core::{
    Command,
    macros::effect,
    render::RenderOperation,
    type_generation::facet::{CodeGenerator, Config, TypeRegistry},
};
use crux_http::protocol::HttpRequest;

use super::{
    facet_groups::{dotnet_build, type_check_with_shell, write_kotlin_shell},
    facet_namespaced_root_effect::{Event, GetToken, ViewModel, add_swift_shell},
    toolchain::{kotlinc_build, swift_build},
};

#[effect(facet_typegen)]
#[facet(facet_generate_attrs::namespace = "Feature")]
pub enum Effect {
    Render(RenderOperation),
    #[codegen(group = "Network")]
    Http(HttpRequest),
    #[codegen(group = "Account")]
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

fn generator() -> CodeGenerator {
    TypeRegistry::new()
        .register_app::<App>()
        .expect("should register the app")
        .build()
        .expect("should build the registry")
}

#[test]
fn the_generated_swift_compiles_with_a_shell() {
    let dir = tempfile::tempdir().expect("should create a temp dir");
    generator()
        .swift(&Config::builder("App", dir.path()).build())
        .expect("swift type generation should succeed");
    let package = dir.path().join("App");
    add_swift_shell(
        &package,
        r#"import App
import CruxHttp
import Feature

@available(macOS 10.15, iOS 13.0, tvOS 13.0, watchOS 6.0, *)
struct Network: Feature.NetworkHandler {
    func http(_ operation: CruxHttp.HttpRequest) async -> CruxHttp.HttpResult { fatalError() }
}

@available(macOS 10.15, iOS 13.0, tvOS 13.0, watchOS 6.0, *)
struct Account: Feature.AccountHandler {
    func getToken(_ operation: Feature.GetToken) async -> Feature.Token {
        Feature.Token(value: "token")
    }
}

@available(macOS 10.15, iOS 13.0, tvOS 13.0, watchOS 6.0, *)
struct Handler: Feature.GroupedEffectHandler {
    let network: any Feature.NetworkHandler
    let account: any Feature.AccountHandler
}

@available(macOS 14.0, iOS 17.0, tvOS 17.0, watchOS 10.0, *)
@MainActor
func run(bridge: any App.CoreBridge) -> App.Core {
    App.Core(bridge: bridge, handler: Handler(network: Network(), account: Account()))
}
"#,
    );

    swift_build(&package);
}

#[test]
fn the_generated_kotlin_compiles_with_a_shell() {
    let dir = tempfile::tempdir().expect("should create a temp dir");
    generator()
        .kotlin(&Config::builder("com.example.shared", dir.path()).build())
        .expect("kotlin type generation should succeed");
    write_kotlin_shell(
        dir.path(),
        r"package shell

import com.example.shared.Core
import com.example.shared.CoreBridge
import com.example.shared.Feature.AccountHandler
import com.example.shared.Feature.EffectHandler
import com.example.shared.Feature.GetToken
import com.example.shared.Feature.NetworkHandler
import com.example.shared.Feature.Token
import com.example.shared.crux_http.HttpRequest
import com.example.shared.crux_http.HttpResult
import kotlinx.coroutines.CoroutineScope

class Network : NetworkHandler {
    override suspend fun http(operation: HttpRequest): HttpResult = TODO()
}

class Account : AccountHandler {
    override suspend fun getToken(operation: GetToken): Token = TODO()
}

class Handler(
    network: NetworkHandler,
    account: AccountHandler,
) : EffectHandler, NetworkHandler by network, AccountHandler by account

fun run(bridge: CoreBridge, scope: CoroutineScope): Core =
    Core(bridge, Handler(Network(), Account()), scope)
",
    );

    kotlinc_build(dir.path());
}

#[test]
fn the_generated_typescript_type_checks_with_a_shell() {
    let dir = tempfile::tempdir().expect("should create a temp dir");
    generator()
        .typescript(&Config::builder("shared_types", dir.path()).build())
        .expect("tsc should type-check the generated package");
    type_check_with_shell(
        dir.path(),
        r#"import { Core, CoreBridge } from "./shared_types";
import { HttpRequest, HttpResult } from "./crux_http";
import {
  AccountHandler,
  GetToken,
  groupedEffectHandler,
  NetworkHandler,
  Token,
} from "./Feature";

class Network implements NetworkHandler {
  http(_operation: HttpRequest): Promise<HttpResult> {
    throw new Error("not called");
  }
}

class Account implements AccountHandler {
  getToken(_operation: GetToken): Promise<Token> {
    throw new Error("not called");
  }
}

export function run(bridge: CoreBridge): Core {
  const handler = groupedEffectHandler({ network: new Network(), account: new Account() });
  return new Core(bridge, handler, () => {});
}
"#,
    );
}

#[test]
fn the_generated_csharp_compiles_with_a_shell() {
    let dir = tempfile::tempdir().expect("should create a temp dir");
    generator()
        .csharp(&Config::builder("Example.Shared", dir.path()).build())
        .expect("c# type generation should succeed");
    fs::write(
        dir.path().join("Shell.cs"),
        r"using System;
using System.Threading.Tasks;
using Example.Shared;
using Example.Shared.CruxHttp;
using Example.Shared.Feature;

namespace Shell;

public sealed class Network : INetworkHandler
{
    public Task<HttpResult> Http(HttpRequest operation) => throw new NotImplementedException();
}

public sealed class Account : IAccountHandler
{
    public Task<Token> GetToken(GetToken operation) => throw new NotImplementedException();
}

public sealed class Handler : IGroupedEffectHandler
{
    public INetworkHandler Network { get; } = new Network();
    public IAccountHandler Account { get; } = new Account();
}

public static class Shell
{
    public static Core Run(ICoreBridge bridge) => new Core(bridge, new Handler());
}
",
    )
    .expect("should write the shell");

    dotnet_build(dir.path());
}
