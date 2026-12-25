//! Naming the FFI bindings the generated `Core` should bridge to.
//!
//! By default the generated shell API stops at [`CoreBridge`][bridge]: the
//! shell writes the handful of lines that carry bytes between `CoreBridge` and
//! whatever binding generator it uses. [`BoltFfi`] removes even that, for the
//! one binding generator Crux ships with — tell type generation the module,
//! package or namespace `BoltFFI` put `CoreFfi` in and it emits an `FfiBridge`
//! over it, plus a one-argument `Core` constructor that uses it.
//!
//! It is opt-in per language, because only the shell knows where the bindings
//! ended up: a language left unconfigured is generated exactly as it was
//! before.
//!
//! [bridge]: crate::type_generation::facet::CodeGenerator

use facet_generate::generation::PackageLocation;

use super::DEFAULT_BOLTFFI_RUNTIME_VERSION;

/// The class `BoltFFI` exports when nothing else is said.
const DEFAULT_CLASS: &str = "CoreFfi";

/// The npm package of the `BoltFFI` runtime. The package that
/// `boltffi pack wasm` writes has a dependency on it.
const RUNTIME_PACKAGE: &str = "@boltffi/runtime";

/// Which `BoltFFI` bindings the generated `FfiBridge` should call, per language.
///
/// Build one with [`BoltFfi::new`] and name each language you want a bridge
/// for; see [`CodeGenerator::boltffi`](crate::type_generation::facet::CodeGenerator::boltffi)
/// for a worked example.
#[derive(Debug, Clone, Default)]
pub struct BoltFfi {
    class: Option<String>,
    swift: Option<SwiftFfi>,
    kotlin: Option<KotlinFfi>,
    typescript: Option<TypeScriptFfi>,
    typescript_runtime: Option<String>,
    csharp: Option<CSharpFfi>,
    csharp_package: Option<CSharpPackage>,
}

/// The `NuGet` package that `boltffi pack csharp` builds.
#[derive(Debug, Clone)]
struct CSharpPackage {
    id: String,
    version: String,
}

/// Where the Swift bindings live: a separate SPM package the generated one has
/// to depend on.
#[derive(Debug, Clone)]
pub struct SwiftFfi {
    /// The module `CoreFfi` is imported from, e.g. `Shared`.
    pub module: String,
    /// The library product that vends the module.
    pub product: String,
    /// The path to the package, relative to the generated one.
    pub package_path: String,
}

/// Where the Kotlin bindings live. `None` is the generated package itself,
/// which is how `boltffi pack android` lays things out when the two are
/// generated into the same source root.
#[derive(Debug, Clone)]
pub struct KotlinFfi {
    /// The package `CoreFfi` is declared in, or `None` for the generated one.
    pub package: Option<String>,
}

/// Where the TypeScript bindings live: an npm package the generated one has to
/// depend on.
#[derive(Debug, Clone)]
pub struct TypeScriptFfi {
    /// The npm package name, e.g. `shared`.
    pub package: String,
    /// Where npm should resolve it from.
    pub location: PackageLocation,
    /// The version range, for a published package. Ignored for a path.
    pub version: Option<String>,
}

/// Where the C# bindings live. `None` is the generated namespace itself.
#[derive(Debug, Clone)]
pub struct CSharpFfi {
    /// The namespace `CoreFfi` is declared in, or `None` for the generated one.
    pub namespace: Option<String>,
}

impl BoltFfi {
    /// A configuration that names no language yet — add one per language you
    /// want an `FfiBridge` for.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// The class `BoltFFI` exports, if it is not called `CoreFfi`.
    ///
    /// The name is used in every language, since it is the Rust type's name
    /// that `BoltFFI` carries across.
    #[must_use]
    pub fn class(mut self, name: &str) -> Self {
        self.class = Some(name.to_string());
        self
    }

    /// Bridge Swift to `CoreFfi` in `module`, assuming the conventional
    /// layout: a package of the same name, one directory up from the generated
    /// one.
    #[must_use]
    pub fn swift(self, module: &str) -> Self {
        let package_path = format!("../{module}");
        self.swift_package(module, module, &package_path)
    }

    /// [`swift`](Self::swift), for a package that is laid out differently.
    #[must_use]
    pub fn swift_package(mut self, module: &str, product: &str, package_path: &str) -> Self {
        self.swift = Some(SwiftFfi {
            module: module.to_string(),
            product: product.to_string(),
            package_path: package_path.to_string(),
        });
        self
    }

    /// Bridge Kotlin to `CoreFfi` in the generated package.
    #[must_use]
    pub fn kotlin(mut self) -> Self {
        self.kotlin = Some(KotlinFfi { package: None });
        self
    }

    /// [`kotlin`](Self::kotlin), for bindings generated into another package.
    #[must_use]
    pub fn kotlin_package(mut self, package: &str) -> Self {
        self.kotlin = Some(KotlinFfi {
            package: Some(package.to_string()),
        });
        self
    }

    /// Bridge TypeScript to `CoreFfi` from the npm package `package`, which is
    /// added to the generated package's dependencies.
    ///
    /// The generated package also depends on `@boltffi/runtime`, at the
    /// version that [`typescript_runtime`](Self::typescript_runtime) sets.
    #[must_use]
    pub fn typescript(self, package: &str, location: PackageLocation) -> Self {
        self.typescript_package(package, location, None)
    }

    /// [`typescript`](Self::typescript), pinning a published package to a
    /// version range.
    #[must_use]
    pub fn typescript_package(
        mut self,
        package: &str,
        location: PackageLocation,
        version: Option<&str>,
    ) -> Self {
        self.typescript = Some(TypeScriptFfi {
            package: package.to_string(),
            location,
            version: version.map(ToString::to_string),
        });
        self
    }

    /// Sets the version of `@boltffi/runtime` that the generated TypeScript
    /// package depends on.
    ///
    /// The default is [`DEFAULT_BOLTFFI_RUNTIME_VERSION`]. The runtime must
    /// have the same wasm ABI as the `boltffi` crate that your app links. If
    /// your app links a different version of `boltffi`, set the same version
    /// here. Use an exact version, not a range, because a range can install a
    /// runtime with a different ABI. The wasm module then fails to load with
    /// `BoltFFI ABI version mismatch`.
    ///
    /// This setting has an effect only if [`typescript`](Self::typescript) or
    /// [`typescript_package`](Self::typescript_package) names a package.
    ///
    /// ```rust
    /// # use crux_core::type_generation::facet::{BoltFfi, PackageLocation};
    /// let ffi = BoltFfi::new()
    ///     .typescript("shared", PackageLocation::Path("../pkg".to_string()))
    ///     .typescript_runtime("0.32.0");
    /// assert_eq!(ffi.typescript_runtime_version(), "0.32.0");
    /// ```
    #[must_use]
    pub fn typescript_runtime(mut self, version: &str) -> Self {
        self.typescript_runtime = Some(version.to_string());
        self
    }

    /// Bridge C# to `CoreFfi` in the generated namespace.
    #[must_use]
    pub fn csharp(mut self) -> Self {
        self.csharp = Some(CSharpFfi { namespace: None });
        self
    }

    /// [`csharp`](Self::csharp), for bindings generated into another namespace.
    #[must_use]
    pub fn csharp_namespace(mut self, ns: &str) -> Self {
        self.csharp = Some(CSharpFfi {
            namespace: Some(ns.to_string()),
        });
        self
    }

    /// Adds a `PackageReference` to the generated C# project for the `NuGet`
    /// package that holds the bindings, which `boltffi pack csharp` builds.
    ///
    /// Use the `package_id` of `[targets.csharp]` in `boltffi.toml`, and the
    /// version of the package that `boltffi` packs.
    ///
    /// This setting has an effect only if [`csharp`](Self::csharp) or
    /// [`csharp_namespace`](Self::csharp_namespace) names C#.
    ///
    /// ```rust
    /// # use crux_core::type_generation::facet::BoltFfi;
    /// let ffi = BoltFfi::new()
    ///     .csharp()
    ///     .csharp_package("CounterApp.Shared.Ffi", "0.1.0");
    /// ```
    #[must_use]
    pub fn csharp_package(mut self, id: &str, version: &str) -> Self {
        self.csharp_package = Some(CSharpPackage {
            id: id.to_string(),
            version: version.to_string(),
        });
        self
    }

    /// The name of the `BoltFFI` class, defaulting to `CoreFfi`.
    #[must_use]
    pub fn class_name(&self) -> &str {
        self.class.as_deref().unwrap_or(DEFAULT_CLASS)
    }

    /// The Swift bindings, if Swift was named.
    #[must_use]
    pub const fn swift_ffi(&self) -> Option<&SwiftFfi> {
        self.swift.as_ref()
    }

    /// The Kotlin bindings, if Kotlin was named.
    #[must_use]
    pub const fn kotlin_ffi(&self) -> Option<&KotlinFfi> {
        self.kotlin.as_ref()
    }

    /// The TypeScript bindings, if TypeScript was named.
    #[must_use]
    pub const fn typescript_ffi(&self) -> Option<&TypeScriptFfi> {
        self.typescript.as_ref()
    }

    /// The C# bindings, if C# was named.
    #[must_use]
    pub const fn csharp_ffi(&self) -> Option<&CSharpFfi> {
        self.csharp.as_ref()
    }

    /// The version of `@boltffi/runtime` for the generated TypeScript package,
    /// defaulting to [`DEFAULT_BOLTFFI_RUNTIME_VERSION`].
    #[must_use]
    pub fn typescript_runtime_version(&self) -> &str {
        self.typescript_runtime
            .as_deref()
            .unwrap_or(DEFAULT_BOLTFFI_RUNTIME_VERSION)
    }

    /// The `package.json` dependency pairs that the generated TypeScript
    /// package needs: the package that holds the bindings, and
    /// `@boltffi/runtime`. Returns an empty list if TypeScript was not named.
    #[must_use]
    pub(crate) fn typescript_manifest_dependencies(&self) -> Vec<String> {
        self.typescript_ffi()
            .map(|ts| {
                vec![
                    ts.manifest_dependency(),
                    format!(
                        r#""{RUNTIME_PACKAGE}": "{}""#,
                        self.typescript_runtime_version()
                    ),
                ]
            })
            .unwrap_or_default()
    }

    /// The `.csproj` line that the generated C# project needs for the package
    /// that holds the bindings. Returns an empty list if C# or the package was
    /// not named.
    #[must_use]
    pub(crate) fn csharp_manifest_dependencies(&self) -> Vec<String> {
        self.csharp_ffi()
            .and(self.csharp_package.as_ref())
            .map(|package| {
                format!(
                    r#"<PackageReference Include="{}" Version="{}" />"#,
                    package.id, package.version
                )
            })
            .into_iter()
            .collect()
    }
}

impl TypeScriptFfi {
    /// The `package.json` dependency pair the generated package needs, in the
    /// shape facet-generate's TypeScript installer merges — `"shared":
    /// "file:../pkg"`.
    #[must_use]
    pub fn manifest_dependency(&self) -> String {
        let version = match &self.location {
            PackageLocation::Path(path) => format!("file:{path}"),
            PackageLocation::Url(url) => self.version.clone().unwrap_or_else(|| url.clone()),
        };
        format!(r#""{}": "{version}""#, self.package)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_class_defaults_to_core_ffi() {
        assert_eq!(BoltFfi::new().class_name(), "CoreFfi");
        assert_eq!(BoltFfi::new().class("MyCore").class_name(), "MyCore");
    }

    #[test]
    fn swift_assumes_a_sibling_package_of_the_same_name() {
        let ffi = BoltFfi::new().swift("Shared");
        let swift = ffi.swift_ffi().expect("swift should be configured");

        assert_eq!(swift.module, "Shared");
        assert_eq!(swift.product, "Shared");
        assert_eq!(swift.package_path, "../Shared");
    }

    #[test]
    fn a_swift_package_can_be_spelled_out() {
        let ffi = BoltFfi::new().swift_package("Shared", "SharedLib", "../../ffi/Shared");
        let swift = ffi.swift_ffi().expect("swift should be configured");

        assert_eq!(swift.product, "SharedLib");
        assert_eq!(swift.package_path, "../../ffi/Shared");
    }

    #[test]
    fn kotlin_and_csharp_default_to_the_generated_package() {
        let ffi = BoltFfi::new().kotlin().csharp();

        assert_eq!(ffi.kotlin_ffi().expect("kotlin").package, None);
        assert_eq!(ffi.csharp_ffi().expect("csharp").namespace, None);

        let ffi = BoltFfi::new()
            .kotlin_package("com.example.ffi")
            .csharp_namespace("Example.Ffi");

        assert_eq!(
            ffi.kotlin_ffi().expect("kotlin").package.as_deref(),
            Some("com.example.ffi")
        );
        assert_eq!(
            ffi.csharp_ffi().expect("csharp").namespace.as_deref(),
            Some("Example.Ffi")
        );
    }

    #[test]
    fn a_typescript_path_becomes_a_file_dependency() {
        let ffi = BoltFfi::new().typescript("shared", PackageLocation::Path("../pkg".to_string()));

        assert_eq!(
            ffi.typescript_ffi()
                .expect("typescript")
                .manifest_dependency(),
            r#""shared": "file:../pkg""#
        );
    }

    #[test]
    fn a_published_typescript_package_uses_its_version() {
        let ffi = BoltFfi::new().typescript_package(
            "shared",
            PackageLocation::Url("https://npmjs.com/shared".to_string()),
            Some("^1.2.3"),
        );

        assert_eq!(
            ffi.typescript_ffi()
                .expect("typescript")
                .manifest_dependency(),
            r#""shared": "^1.2.3""#
        );
    }

    #[test]
    fn a_typescript_package_also_depends_on_the_runtime() {
        let ffi = BoltFfi::new().typescript("shared", PackageLocation::Path("../pkg".to_string()));

        assert_eq!(
            ffi.typescript_manifest_dependencies(),
            vec![
                r#""shared": "file:../pkg""#.to_string(),
                format!(r#""@boltffi/runtime": "{DEFAULT_BOLTFFI_RUNTIME_VERSION}""#),
            ]
        );
    }

    /// The package that `boltffi pack wasm` publishes accepts any runtime too,
    /// so a published package gets the same dependency as a path.
    #[test]
    fn a_published_typescript_package_also_depends_on_the_runtime() {
        let ffi = BoltFfi::new()
            .typescript_runtime("0.32.0")
            .typescript_package(
                "shared",
                PackageLocation::Url("https://npmjs.com/shared".to_string()),
                Some("^1.2.3"),
            );

        assert_eq!(
            ffi.typescript_manifest_dependencies(),
            vec![
                r#""shared": "^1.2.3""#.to_string(),
                r#""@boltffi/runtime": "0.32.0""#.to_string(),
            ]
        );
    }

    #[test]
    fn the_runtime_is_not_a_dependency_without_typescript() {
        let ffi = BoltFfi::new().swift("Shared").typescript_runtime("0.32.0");

        assert_eq!(ffi.typescript_manifest_dependencies(), Vec::<String>::new());
    }

    /// `crux_core` does not link `boltffi`, so the test reads the version that
    /// the repository pins in `lib.just`. An upgrade of `boltffi` must also
    /// change the default runtime version.
    #[test]
    fn the_default_runtime_is_the_boltffi_version_of_the_repository() {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../lib.just");
        let lib = std::fs::read_to_string(path).expect("should read lib.just");
        let pinned = lib
            .lines()
            .find_map(|line| line.strip_prefix("boltffi_version := "))
            .expect("lib.just should set boltffi_version")
            .trim()
            .trim_matches('"');

        assert_eq!(DEFAULT_BOLTFFI_RUNTIME_VERSION, pinned);
    }

    #[test]
    fn a_csharp_package_becomes_a_package_reference() {
        let ffi = BoltFfi::new()
            .csharp()
            .csharp_package("CounterApp.Shared.Ffi", "0.1.0");

        assert_eq!(
            ffi.csharp_manifest_dependencies(),
            vec![r#"<PackageReference Include="CounterApp.Shared.Ffi" Version="0.1.0" />"#]
        );
    }

    #[test]
    fn a_csharp_package_is_not_a_dependency_without_csharp() {
        let ffi = BoltFfi::new().csharp_package("CounterApp.Shared.Ffi", "0.1.0");

        assert_eq!(ffi.csharp_manifest_dependencies(), Vec::<String>::new());
    }

    /// An unnamed language keeps today's output, so the absence has to survive
    /// the builder.
    #[test]
    fn a_language_that_is_not_named_stays_unconfigured() {
        let ffi = BoltFfi::new().swift("Shared");

        assert!(ffi.kotlin_ffi().is_none());
        assert!(ffi.typescript_ffi().is_none());
        assert!(ffi.csharp_ffi().is_none());
    }
}
