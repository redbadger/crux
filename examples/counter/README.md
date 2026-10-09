# Counter example

Simple counter example, with tests. This is the starting point for understanding
Crux.

## Architecture

The `shared` directory is a crate that implements the shared crux core. It contains:

- An `Event` with three variants: `Increment`, `Decrement` and `Reset`
- A `Model` with a `count` field
- Tests that ensure events update the `Model` correctly and produce the desired
  effects.

The `ffi` directory is a crate (`shared_ffi`) that exports the core to the
Swift, Kotlin, TypeScript and C# shells through BoltFFI, and holds the `codegen`
binary that generates their types. The Rust shells depend on `shared` directly.

## Shells

- SwiftUI (iOS/macOS) — `apple/`
- Android/Kotlin — `Android/`
- WinUI3 / C# (Windows, .NET 10) — `windows/`
- Leptos — `web-leptos/`
- NextJS — `web-nextjs/`
- Yew — `web-yew/`
- Dioxus — `web-dioxus/`
- React Router — `web-react-router/`
- Tauri — `tauri/`
- TUI (ratatui) — `tui/`
- Embedded firmware (Circuit Playground Bluefruit, `no_std`) — `cpb/`

The Swift, Kotlin, TypeScript and C# shells use the `Core` that type
generation emits: the codegen binary is told where `boltffi pack` puts the FFI
bindings (with `.boltffi(..)`), so each shell constructs `Core` from an
`EffectHandler` and never touches the FFI itself. Counter's only effect is
`Render`, which the generated `Core` handles, so the handlers are empty.

For the hand-written version of these shells, which wraps `CoreFfi`
directly as Part I of the book walks through, see
[`counter-tutorial`](../counter-tutorial).

## Running

1. Choose a shell you're interested in, i.e. `apple` or `Android`.
2. In the shell's directory, run `just doctor` to make sure you have the right
  tools installed
3. Run `just dev` to generate code and build that shell
4. Run `just run` in the shell directory. This recipe builds the shell and
  opens it in a simulator, emulator, browser, desktop window or terminal. To
  use the IDE (Xcode, Android Studio or Visual Studio), run `just open`. For
  `cpb`, follow its [README](./cpb/README.md) instead.

### On Windows

Windows support is partial:

- `windows` (WinUI3) is covered by CI.
- `Android` and `tauri` have Windows-specific recipes. CI builds both on
  Windows.
- `shared` and `tui` set `windows-shell`, and their recipes are plain `cargo`
  commands. They are untested on Windows.
- `web-leptos` and `web-yew` have no Windows-specific recipes, but nothing
  POSIX-only in them either. just's default shell is `sh`, so they can work
  where Git Bash or a similar shell is on `PATH`.
- `web-dioxus`, `web-nextjs` and `web-react-router` use `rm -rf`, so they need
  porting before they will run.

The ported directories set `windows-shell` so their recipes run through
`powershell.exe`, which ships with Windows. You do not need PowerShell 7.
The top-level `examples/Justfile` also runs the other examples, which do not
set `windows-shell` yet.

Gradle and pnpm both create paths long enough to hit the 260-character
`MAX_PATH` limit, so enable long path support before building the `Android`
shell, from an elevated prompt:

```powershell
Set-ItemProperty 'HKLM:\SYSTEM\CurrentControlSet\Control\FileSystem' `
  -Name LongPathsEnabled -Value 1
```

Run `just doctor` in the shell directory first. It reports each missing tool
with the command that installs it.
