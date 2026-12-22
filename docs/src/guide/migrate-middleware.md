# Moving from middleware to the effect router

`crux_core::middleware` is deprecated in `crux_core` 0.21, and we plan to
remove it in 0.22. The [effect router](../part-3/effect-router.md) replaces it.
Both let you handle some effects in Rust, next to the core. This guide is for
you if you have an app that uses middleware, and it takes you through the
change one step at a time.

Your app doesn't change at all. The `Event`, the `Effect` enum, the `update`
function and their tests stay as they are. The work is in your middleware, in
the FFI module that builds the bridge, and in the place where each shell
receives effects.

```admonish note title="This guide is not about crux_http middleware"
`crux_http::middleware` is a different API with a similar name. It wraps the
HTTP requests that `crux_http` sends, and it isn't deprecated.
```

## What replaces what

| Middleware | Effect router |
| --- | --- |
| `EffectMiddleware::try_process_effect` | a handler method that takes a `Request<Op>` |
| `EffectResolver::resolve` | `ResolveSink::resolve_request`, called through a `Weak` reference |
| `.handle_effects_using(..)` | an arm in the routing closure, and a field in your `Routes` type |
| `.map_effect::<E>()` | `E::from(effect)` in the last arm of the routing closure |
| `.bridge::<Format>(callback)` | the `Serialized` lane, and a call to your callback in the same arm |
| `middleware::Bridge` with no other layers | `crux_core::bridge::Bridge` |
| `middleware::{BincodeFfiFormat, JsonFfiFormat, FfiFormat}` | the same names in `crux_core::bridge` |

The example in this guide is a counter with a "random" button. The app
requests a `RandomNumberRequest(from, to)`, and Rust code on a background
thread answers it with a `RandomNumber`. Most of the "after" code comes from the
[counter-routing](https://github.com/redbadger/crux/tree/master/examples/counter-routing)
example, where you can see it in place.

## 1. Turn the middleware into a handler

The middleware implements `EffectMiddleware`. It receives the operation and an
`EffectResolver`, and sends both to a worker thread:

```rust,ignore
// Rust: before
use std::{
    sync::mpsc::{Sender, channel},
    thread::spawn,
};

use crux_core::middleware::{EffectMiddleware, EffectResolver};
use rand::{RngExt, SeedableRng, TryRng as _, rngs::{StdRng, SysRng}};

use crate::capabilities::{RandomNumber, RandomNumberRequest};

pub struct RngMiddleware {
    jobs_tx: Sender<(RandomNumberRequest, EffectResolver<RandomNumber>)>,
}

impl RngMiddleware {
    pub fn new() -> Self {
        let (jobs_tx, jobs_rx) = channel::<(RandomNumberRequest, EffectResolver<RandomNumber>)>();

        // Persistent background worker
        spawn(move || {
            let mut sys_rng = SysRng;
            let mut rng =
                StdRng::seed_from_u64(sys_rng.try_next_u64().expect("could not seed RNG"));

            while let Ok((RandomNumberRequest(from, to), mut resolver)) = jobs_rx.recv() {
                let out = rng.random_range(from as i64..=to as i64) as isize;

                resolver.resolve(RandomNumber(out));
            }
        });

        Self { jobs_tx }
    }
}

impl EffectMiddleware for RngMiddleware {
    type Op = RandomNumberRequest;

    fn try_process_effect(
        &self,
        operation: RandomNumberRequest,
        resolver: EffectResolver<RandomNumber>,
    ) {
        self.jobs_tx
            .send((operation, resolver))
            .expect("Job failed to send to worker thread");
    }
}
```

A handler doesn't implement a trait. It is a type of your own, with a method
that takes the whole `Request`:

```rust,no_run,noplayground
// Rust: after
{{#include ../../../examples/counter-routing/shared/src/rng_handler.rs}}
```

The worker thread is almost the same. There are three differences:

- **The request carries the operation.** Read it from `request.operation`, and
  keep the `Request`, because you need it to send the answer.
- **The handler is given a way back to the core.** The `Weak` reference points
  to something that implements `ResolveSink` for this operation, which is the
  router. The router owns the handler, so a strong reference would be a cycle.
- **The answer goes through `resolve_request`.** It resolves the request, and
  then the router routes the effects that follow. If the router is gone, the
  upgrade fails, and there is nothing left to answer.

## 2. Group the handlers in a `Routes` type

A middleware stack holds each middleware in a layer. The router holds its
handlers in one type that you write, with a field for each. Give it a
`Serialized` lane for the effects that go to the shell:

```rust,no_run,noplayground
// Rust: after
{{#include ../../../examples/counter-routing/shared/src/ffi.rs:routes}}
```

## 3. Replace the stack with a routing closure

With middleware, `CoreFfi` builds the stack from the core outwards, and its
type names every layer:

```rust,ignore
// Rust: before
use std::sync::Arc;

use crux_core::{
    Core,
    bridge::EffectId,
    middleware::{BincodeFfiFormat, Bridge, HandleEffectLayer, Layer as _, MapEffectLayer},
};

pub struct CoreFfi {
    core: Bridge<
        MapEffectLayer<HandleEffectLayer<Core<Counter>, RngMiddleware>, Effect>,
        BincodeFfiFormat,
    >,
}

impl CoreFfi {
    pub fn new(shell: Arc<dyn CruxShell>) -> Self {
        let core = Core::<Counter>::new()
            .handle_effects_using(RngMiddleware::new())
            .map_effect::<Effect>()
            .bridge::<BincodeFfiFormat>(move |bytes| {
                shell.process_effects(bytes.expect("effect requests should encode"));
            });

        Self { core }
    }

    pub fn update(&self, data: &[u8]) -> Vec<u8> {
        let mut effects = Vec::new();
        self.core
            .update(data, &mut effects)
            .expect("event should deserialize");

        effects
    }

    pub fn resolve(&self, effect_id: u32, data: &[u8]) -> Vec<u8> {
        let mut effects = Vec::new();
        self.core
            .resolve(EffectId::from(effect_id), data, &mut effects)
            .expect("failed to resolve effect");

        effects
    }
}
```

With the router, each layer becomes part of one `match`. In the example, the
native code is the first of the two blocks, and the WebAssembly code is the
second. [WebAssembly](#webassembly) has its own section below.

```rust,no_run,noplayground
// Rust: after
{{#include ../../../examples/counter-routing/shared/src/ffi.rs:ffi_new}}
```

The FFI's own `Effect` enum and its `From` implementation can stay as they are.
If you narrowed the enum with `.map_effect()`, so that it doesn't have a
`Random` variant, the same `From` implementation now runs in the last arm.

`update`, `resolve` and `view` move to the `Serialized` lane, which is at
`self.router.routes.serialized`. The router sends every effect to the
callback, so `update` and `resolve` don't have anything to return. They return
an empty `Vec`, which keeps the signatures the same for your shells:

```rust,no_run,noplayground
// Rust: after
{{#include ../../../examples/counter-routing/shared/src/ffi.rs:ffi_update}}
```

### More than one middleware

If your stack has several middlewares, move them all into the same router. Each
one becomes a field in the `Routes` type and an arm in the closure:

```rust,ignore
// Rust: before
let core = Core::<Counter>::new()
    .handle_effects_using(RngMiddleware::new())
    .handle_effects_using(StoreMiddleware::new())
```

```rust,ignore
// Rust: after
move |effect| match effect {
    crate::Effect::Random(request) => routes.rng_handler.process(request),
    crate::Effect::Store(request) => routes.store_handler.process(request),
    effect => {
        // the `Serialized` lane, as before
    }
}
```

The effects that follow an answer go through the whole closure again. So a
handler can cause effects that a different handler answers, in any order.

## 4. Check how each shell receives effects

```admonish warning
Do not process the bytes inside the callback. The router calls it on the
thread that called `update` or `resolve`, before that call has returned.
```

The timing of the callback can break a shell that worked with middleware. The
middleware bridge returned most effects from `update` and `resolve`, and used
the callback only for the effects that followed an answer from a middleware.
The router uses the callback for all of them. Store the bytes, or post them,
and process them when the call into the core is over.

The bytes have the same format as before, so the generated `Core` takes them
in its `process(bytes)` method in the same way. Check these points in each
language:

- **Swift.** Put the bytes on an `AsyncStream`, and read it in one task on the
  main actor. One reader keeps the batches in order.
- **Kotlin.** Post each batch with `Dispatchers.Main`. Do not use
  `Dispatchers.Main.immediate`, because it runs the batch inline when the
  callback arrives on the main thread.
- **TypeScript.** If you use the router in WebAssembly, defer each batch, for
  example with `queueMicrotask`. With the plain bridge, the callback isn't
  called at all.

If your shell already did this for middleware, only names and comments have to
change. The [effect router chapter](../part-3/effect-router.md#in-the-shell)
shows the Swift code in full, and explains the Kotlin code.

## WebAssembly

There are no threads on `wasm32-unknown-unknown`, so a handler that uses
`std::thread::spawn` doesn't work there. You have two options.

**Let the shell answer.** If your middleware was only on native targets, keep
it that way. Use the plain `crux_core::bridge::Bridge` for WebAssembly, as the
example does. It doesn't need a callback, because `update` and `resolve` return
every effect:

```rust,ignore
// Rust: before
Core::<Counter>::new().bridge::<BincodeFfiFormat>(callback)
```

```rust,ignore
// Rust: after
Bridge::<Counter>::new(Core::new())
```

**Answer in Rust, in an async task.** If your middleware used
`spawn_local`, the handler can use it too. The task runs after the current call
has returned, on the same thread:

```rust,ignore
// Rust: after
use std::sync::Weak;

use crux_core::{Request, effects::ResolveSink};
use wasm_bindgen_futures::spawn_local;

use crate::capabilities::{RandomNumber, RandomNumberRequest};

pub struct RngHandler {
    sink: Weak<dyn ResolveSink<RandomNumberRequest> + Send + Sync>,
}

impl RngHandler {
    pub fn new(sink: Weak<dyn ResolveSink<RandomNumberRequest> + Send + Sync>) -> Self {
        Self { sink }
    }

    pub fn process(&self, mut request: Request<RandomNumberRequest>) {
        let sink = self.sink.clone();

        spawn_local(async move {
            let RandomNumberRequest(from, to) = request.operation;
            let out = random_number(from, to).await;

            if let Some(sink) = sink.upgrade() {
                sink.resolve_request(&mut request, RandomNumber(out))
                    .expect("resolving a random number should succeed");
            }
        });
    }
}
```

## Rust shells without a bridge

A shell written in Rust can call a middleware stack directly, through the
`Layer` trait. It handles the effects that `update` returns, and gives a
callback for the effects that come later:

```rust,ignore
// Rust: before
let core = Core::<Counter>::new().handle_effects_using(RngMiddleware::new());

for effect in core.update(event, on_later_effects) {
    handle_effect(effect);
}
```

With the router, the last arm of the closure hands each effect to your shell.
You don't need a `Serialized` lane or an FFI `Effect` enum, so the handler can
be the only field in the `Routes` type. A channel is a good way to carry the
effects, because it also makes the shell process them after `update` returns:

```rust,ignore
// Rust: after
let (effects_tx, effects_rx) = channel();

let router = EffectRouter::new(Core::<Counter>::new(), move |routes: EffectRoutes| {
    move |effect| match effect {
        Effect::Random(request) => routes.rng_handler.process(request),
        effect => effects_tx.send(effect).expect("shell should be listening"),
    }
});

router.update(event);
```

The shell reads the effects from `effects_rx`. When it has an output, it calls
`router.resolve(&mut request, output)`, and the effects that follow arrive on
the same channel.

## What behaves differently

### Every shell effect arrives through the callback

[Step 4](#4-check-how-each-shell-receives-effects) covers the main effect of
this change. There are two smaller ones:

- Each call to the callback carries the request for one effect. The middleware
  bridge sent all the effects of one step in one batch.
- The first call can come during the first `update`. With middleware, it came
  after the first answer from a middleware. So the shell must have the callback
  ready before it sends an event.

### Nothing stops a handler that resolves too early

```admonish warning
Do not call `resolve_request` or `EffectRouter::resolve` inside the routing
closure. Send the work to a thread, a task or a channel, and resolve the
request from there.
```

`EffectResolver::resolve` panics if a middleware calls it before
`try_process_effect` returns. The router doesn't have this check. An early call
works, but it is recursive: it runs the app's `update` and routes the effects
that follow, all inside the closure. Those effects are then handled before
other effects that the app requested first. If each answer leads to another
request of the same kind, the stack grows until it overflows.

If you want to handle an effect synchronously, use the `Buffer` lane. The
closure pushes the request, and your code drains the buffer after `update` or
`resolve` returns.

### Errors from `resolve` are returned

`EffectResolver::resolve` doesn't return anything, so the middleware drops the
error. `resolve_request` returns a `Result`, and the handler decides what to do.
If it calls `expect`, an error now panics on the handler's thread. This table
shows when that can happen:

| The request | The result of `resolve_request` |
| --- | --- |
| a request that the app still waits for | `Ok(())` |
| a request that the app cancelled | `Ok(())`, and the output is ignored |
| a request that already has an answer | `Err(ResolveError::Never)` |
| a notification | `Err(ResolveError::Never)` |
| a stream that the app no longer reads | `Err(ResolveError::FinishedMany)` |

So `expect` is a good choice for a handler that answers each request once. A
handler for a stream can't know when the app stops reading, so make it stop at
the first error:

```rust,ignore
// Rust: after
for item in items {
    let Some(sink) = sink.upgrade() else { break };

    if sink.resolve_request(&mut request, item).is_err() {
        break;
    }
}
```

### The operation kind is on the request's handle

`resolver.kind()` tells a middleware if it holds a notification, a request or a
stream. In a handler, call `request.handle.kind()`:

```rust,ignore
// Rust: after
match request.handle.kind() {
    OperationKind::Notify => { /* do the work, and don't resolve */ }
    OperationKind::Request => { /* resolve once */ }
    OperationKind::Stream => { /* resolve once for each item */ }
}
```

Read the kind before you resolve. A request that has its answer reports
`Notify`, as it did with middleware.

`try_process_effect` receives the operation by value. If your handler needs
that too, `request.split()` gives you the operation and its `RequestHandle`.
`resolve_request` only takes a whole `Request`, so resolve the handle with
`EffectRouter::resolve` instead. The handler must then hold a `Weak` reference
to the router type itself:

```rust,ignore
// Rust: after
let (operation, mut handle) = request.split();
let output = do_work(operation);

if let Some(router) = router.upgrade() {
    router.resolve(&mut handle, output)?;
}
```

### There are no custom layers

`Layer` is a public trait, so a stack can have a layer of your own that changes
the events, the effects or the view model. The router always wraps the `Core`
directly, and it only sees effects. Move the code that changes effects to the
routing closure. Move the rest to your own FFI type: change an event before
you call `EffectRouter::update`, and change the view model that
`EffectRouter::view` returns.

## Checklist

- [ ] Each `EffectMiddleware` is now a handler that takes a `Request<Op>` and
      holds a `Weak` reference to a `ResolveSink`.
- [ ] No handler blocks, or resolves its request, inside the routing closure.
- [ ] Each handler for a stream stops when `resolve_request` returns an error.
- [ ] A `Routes` type holds the `Serialized` lane and every handler.
- [ ] The routing closure has an arm for each handler, and its last arm sends
      everything else to the shell.
- [ ] No shell processes effects inside the callback.
- [ ] The WebAssembly build uses `crux_core::bridge::Bridge`, or handlers that
      use `spawn_local`.
- [ ] `crux_core::middleware` isn't in any `use` statement.

If something in your middleware has no place in the router, please
[open an issue](https://github.com/redbadger/crux/issues) and tell us, before we
remove the module.
