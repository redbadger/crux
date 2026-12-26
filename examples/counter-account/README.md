# Counter (account) example

This example shows a host app that nests a packaged app. The host is a
counter, and the package signs a user in and out. The counter keeps one count
for each user.

The example belongs to the spike for the
[nested effects RFC](../../docs/src/rfcs/nested-effects.md). It uses the
`#[effect(nested(app = ...))]` attribute and the type generation of the spike, which are
not in a release of Crux.

## Architecture

The example has two crates:

- `account` is the package. It is a full `App` with its own `Event`, `Model`,
  `ViewModel` and `Effect`. It stores the name of the signed-in user in the
  key-value store. It has no type generation attributes of its own, so it can
  also run standalone.
- `app` is the host. Its `Effect` has an `Account(account::Effect)` variant
  with the `#[effect(nested(app = account::App))]` attribute. The attribute
  puts the types of the package in the `Account` namespace in type generation,
  which the variant name gives. The host gives each `Account` event to the
  package.

The package tells the host when the signed-in user changes. It sends the
output events `SignedIn` and `SignedOut` of its `OutputEvent` enum with
`Command::event`. The host translates them into its own `UserChanged` event
when it lifts the package's commands. Then the host loads the count of the
new user, or clears the count. The output events are not in the bridge or in
type generation, so the shells never see them. When the package runs
standalone, it ignores its own output events.

The host and the package both use the key-value store. The host stores the
count under `count/<user>`, and the package stores the user under
`account/user`. The shell keeps the two stores apart:

- The Swift shell has two handlers. `CounterHandler` implements
  `App.EffectHandler`, and `AccountHandler` implements
  `Account.EffectHandler`. Each handler uses `UserDefaults` with its own key
  prefix.
- The Leptos shell matches the `Effect::Account(..)` variants in its effect
  loop. It uses `localStorage` with a different key prefix for each store.

The package renders its own view model. The view model of the host holds that
view model, so each shell treats a render of the package as a render of the
whole view. The generated Swift `Core` does this for you. The Leptos shell
matches `Effect::Account(account::Effect::Render(_))` itself.

## Shells

- SwiftUI (iOS and macOS): `apple/`
- Leptos: `web-leptos/`

The example has no Android shell and no Next.js shell. The spike supports
nested effects only in Swift shells and Rust shells.

## Running

1. Go to the directory of a shell, `apple` or `web-leptos`.
2. Run `just doctor` to make sure that you have the necessary tools.
3. Run `just dev` to generate the code and build the shell.
4. Run `just run`. This recipe builds the shell and opens it in the iOS
   Simulator or in a browser. To use Xcode, run `just open`.

To run the tests of the two crates, run `just app/test` in this directory.
