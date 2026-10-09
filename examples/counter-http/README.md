# Counter (HTTP) example

Builds on the [`counter`](../counter/) example by adding HTTP requests and
Server-Sent Events. The counter state lives on a shared server at
[crux-counter.fly.dev](https://crux-counter.fly.dev), so updates from one client
are visible to all connected clients.

## Architecture

The `shared` directory adds two capabilities on top of the basic counter:

- `crux_http` for GET/POST requests to the shared counter API
- A custom [SSE capability](./shared/src/sse.rs) that streams
  updates from the server
- Optimistic updates: the UI updates immediately, then reconciles when the
  server responds

The `ffi` directory is a crate (`shared_ffi`) that exports the core to the
Swift, Kotlin and TypeScript shells through BoltFFI, and holds the `codegen`
binary that generates their types. The Leptos shell depends on `shared`
directly.

## Shells

- SwiftUI (iOS/macOS): `apple/`
- Android/Kotlin: `Android/`
- Leptos: `web-leptos/`
- NextJS: `web-nextjs/`
- Embedded firmware (Circuit Playground Bluefruit, `no_std`, over BLE): `cpb/`

The Swift, Kotlin and TypeScript shells use the `Core` that type generation
emits: the codegen binary is told where `boltffi pack` puts the FFI bindings
(with `.boltffi(..)`), so each shell constructs `Core` from an
`EffectHandler` and never touches the FFI itself. Each shell sends HTTP
requests with a client of its own (`SessionHttpHandler` in Swift,
`KtorHttpHandler` in Kotlin and `FetchHttpHandler` in TypeScript). The shell's
`http` method is one line that delegates to that client.

Server-Sent Events are this app's own capability, so each shell implements
the `serverSentEvents` stream method itself,
sending every chunk it reads into the `EffectSink` it is given, and then
`Done`. That is the pattern for any custom capability.

## Running

1. Choose a shell you're interested in, i.e. `apple` or `android`.
2. In the shell's directory, run `just doctor` to make sure you have the right
  tools installed
3. Run `just dev` to generate code and build that shell
4. Run `just run` in the shell directory. This recipe builds the shell and
  opens it in the iOS Simulator, an Android emulator or a browser. To use the
  IDE, run `just open`. For `cpb`, follow its [README](./cpb/README.md)
  instead.
