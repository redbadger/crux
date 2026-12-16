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
