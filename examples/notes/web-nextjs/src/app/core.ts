// Must come first: patches `WebAssembly.instantiate` so automerge can reach
// `crypto.getRandomValues` through boltffi's stubbed wasm-bindgen imports.
// See the module for the full explanation — importing it before anything that
// evaluates `shared` (which now happens through `shared_types/app`, because
// the generated `FfiBridge` calls into it) is what guarantees the patch is
// installed before the WASM module loads.
// oxlint-disable-next-line import/no-unassigned-import -- the import installs the patch
import "./wasm-getrandom";

import type {
  EffectHandler,
  EffectSink,
  Message,
  Publish,
  Subscribe,
  ViewModel,
} from "shared_types/app";
import type { GetValue, SetValue, ValueResult } from "shared_types/crux_kv";
import type { ClearTimer, NotifyAfter, TimerId } from "shared_types/crux_time";
import { Core } from "shared_types/app";
import { valueBytes, valueNone, valueResultOk } from "shared_types/crux_kv";
import { RefObject } from "react";

export type SyncMessage = {
  kind: "change" | "reset";
  data?: number[];
};

/// The shell's side of the effect protocol.
///
/// `NotesHandler` implements the generated `EffectHandler`: one method per
/// operation the app declares, each returning the single output that operation
/// is answered with. The generated `EffectDispatcher` does the resolving —
/// nothing here calls `resolve` by hand, and there is no `render` method
/// because the generated `Core` handles `Render` itself.
export class NotesHandler implements EffectHandler {
  /// Live timeouts, so a `ClearTimer` can cancel the one it names — each paired
  /// with the `resolve` of the `NotifyAfter` promise it belongs to.
  private readonly timers = new Map<
    bigint,
    { handle: number; resolve: (id: TimerId) => void }
  >();

  constructor(
    private readonly channel: RefObject<BroadcastChannel | null>,
    private readonly subscription: RefObject<EffectSink<Message> | null>,
  ) {}

  publish(operation: Publish): void {
    const message: SyncMessage = {
      kind: "change",
      data: operation.value,
    };
    this.channel.current?.postMessage(message);
  }

  subscribe(_operation: Subscribe, sink: EffectSink<Message>): void {
    // Every message a peer broadcasts becomes one item on this sink, for as
    // long as the page lives. See `onMessage` in `page.tsx`.
    this.subscription.current = sink;
  }

  kvGet(operation: GetValue): Promise<ValueResult> {
    const data = window.localStorage.getItem(operation.key);
    const bytes: number[] = data == null ? [] : JSON.parse(data);

    console.log(`Loaded document (${bytes.length} bytes)`);
    return Promise.resolve(
      valueResultOk(bytes.length === 0 ? valueNone() : valueBytes(bytes)),
    );
  }

  kvSet(operation: SetValue): Promise<ValueResult> {
    console.log(`Saving document (${operation.value.length} bytes)`);
    window.localStorage.setItem(
      operation.key,
      JSON.stringify(Array.from(operation.value)),
    );
    return Promise.resolve(valueResultOk(valueNone()));
  }

  /// `NotifyAfter` is answered exactly once, with the id of the timer that
  /// fired. If `ClearTimer` arrives first the timeout is cancelled and the promise
  /// settles there and then, answering anyway — harmless, because the core
  /// stops listening for this request the moment it clears the timer.
  timeNotifyAfter(operation: NotifyAfter): Promise<TimerId> {
    const milliseconds = Number(operation.duration.nanos) / 1e6;
    const timerId = operation.id.value;

    return new Promise((resolve) => {
      const handle = window.setTimeout(() => {
        this.timers.delete(timerId);
        resolve(operation.id);
      }, milliseconds);
      this.timers.set(timerId, { handle, resolve });
    });
  }

  /// `ClearTimer` is a request: drop the timer and answer with the id it named.
  timeClear(operation: ClearTimer): Promise<TimerId> {
    const timerId = operation.id.value;
    const timer = this.timers.get(timerId);
    if (timer !== undefined) {
      window.clearTimeout(timer.handle);
      this.timers.delete(timerId);
      // Settle the `timeNotifyAfter` promise rather than leaving it pending.
      // Nothing acts on it — the core is no longer listening for that request.
      timer.resolve(operation.id);
    }

    return Promise.resolve(operation.id);
  }
}

/// Everything the shell has to write to run a Crux core: an `EffectHandler`
/// for the app's operations and a callback for the view model. `Core.create`
/// waits for the wasm module, builds the generated `FfiBridge` over it, and
/// owns the loop between them.
export function createCore(
  onView: (view: ViewModel) => void,
  channel: RefObject<BroadcastChannel | null>,
  subscription: RefObject<EffectSink<Message> | null>,
): Promise<Core> {
  return Core.create(new NotesHandler(channel, subscription), onView);
}
