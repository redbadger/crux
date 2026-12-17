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
