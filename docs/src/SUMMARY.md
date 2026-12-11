# Summary

[Overview](./overview.md)
[Motivation](./motivation.md)

# Getting started

1. [Setting up](./getting_started/index.md)
1. [The core](./getting_started/core.md)
1. [The shell](./getting_started/shell.md)
1. [Adding a capability](./getting_started/capabilities.md)

# Part I - How Crux works (a counter by hand)

1. [A very basic app](./part-1/basic_app.md)
1. [Testing](./part-1/testing.md)
1. [The shell](./part-1/shell.md)
   1. [iOS/macOS](./part-1/shell/apple/index.md)
   1. [Android](./part-1/shell/android/index.md)
      1. [Reducing APK size](./part-1/shell/android/android-apk-shrink.md)
   1. [React](./part-1/shell/web/react.md)
   1. [Leptos](./part-1/shell/web/leptos.md)

# Part II - A real app

1. [The Weather App](./part-2/weather_app.md)
1. [The Elm Architecture](./part-2/elm_architecture.md)
1. [App lifecycle](./part-2/app_lifecycle.md)
1. [Nested state machines](./part-2/nested_state_machines.md)
1. [Managed Effects](./part-2/effects.md)
1. [Testing with Effects](./part-2/testing-effects.md)
1. [Building Capabilities](./part-2/capabilities.md)
1. [The shell](./part-2/shell.md)
   1. [iOS/macOS](./part-2/shell/ios.md)
   1. [Android](./part-2/shell/android.md)
   1. [React](./part-2/shell/react.md)
   1. [Leptos](./part-2/shell/leptos.md)

# Part III - Advanced topics

1. [Effect router](./part-3/effect-router.md)
1. [Middleware](./part-3/middleware.md)
1. [Accessibility](./part-3/accessibility.md)
1. [Other platforms](./part-3/platforms.md)
   1. [TypeScript and React Router](./part-3/platforms/react-router.md)
   1. [Rust and Yew](./part-3/platforms/yew.md)
   1. [Rust and Dioxus](./part-3/platforms/dioxus.md)
   1. [Tauri](./part-3/platforms/tauri.md)
   1. [Ratatui](./part-3/platforms/ratatui.md)

# Part IV - Understanding Internals

1. [Command runtime](./part-4/runtime.md)
1. [Type generation](./part-4/typegen.md)

# Guides

1. [Upgrading from 0.20 to 0.21](./guide/upgrade-0.21.md)
1. [Migrating crux_http to native http types](./guide/migrate-crux-http.md)
1. [Handling crux_http rejections](./guide/http-rejections.md)
1. [Migrating to per-operation types](./guide/migrate-per-operation-types.md)
1. [Migrating from Capabilities to Command](./guide/migrate-capabilities-to-command.md)

# RFCs

1. [Command API](./rfcs/command.md)
1. [Typegen](./rfcs/typegen.md)
1. [Effect Router](./rfcs/effect-router.md)
1. [Decouple crux_http from http-types](./rfcs/decouple-from-http-types.md)
1. [Per-operation types with static request kinds](./rfcs/per-operation-types.md)
1. [A generated shell-side Core](./rfcs/generated-core.md)
1. [Capability contracts in the generated EffectHandler](./rfcs/documented-effect-handlers.md)
1. [App-declared effect groups](./rfcs/effect-groups.md)
1. [Nesting a Crux app in a host app](./rfcs/nested-effects.md)
