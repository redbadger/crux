use std::rc::Rc;

use crux_core::{Request, Resolvable, capability::Operation};
use leptos::prelude::*;

use app::{App, Effect, Event, ViewModel};

use crate::kv::KeyValueStore;

pub type Core = Rc<app::Core<App>>;

/// The store of the counter.
const COUNTER_STORE: KeyValueStore = KeyValueStore::new("counter.");
/// The store of the account package, apart from the store of the counter.
const ACCOUNT_STORE: KeyValueStore = KeyValueStore::new("account.");

pub fn new() -> Core {
    Rc::new(app::Core::new())
}

pub fn update(core: &Core, event: Event, render: WriteSignal<ViewModel>) {
    log::debug!("event: {event:?}");

    for effect in core.process_event(event) {
        process_effect(core, effect, render);
    }
}

pub fn process_effect(core: &Core, effect: Effect, render: WriteSignal<ViewModel>) {
    match effect {
        // The account package renders its own view model. The view model of
        // the counter holds it, so a render of the package is a render of
        // the whole view.
        Effect::Render(_) | Effect::Account(account::Effect::Render(_)) => {
            render.update(|view| *view = core.view());
        }

        Effect::KvGet(mut request) => {
            let output = COUNTER_STORE.get(&request.operation);
            resolve(core, &mut request, output, render);
        }
        Effect::KvSet(mut request) => {
            let output = COUNTER_STORE.set(&request.operation);
            resolve(core, &mut request, output, render);
        }

        Effect::Account(account::Effect::KvGet(mut request)) => {
            let output = ACCOUNT_STORE.get(&request.operation);
            resolve(core, &mut request, output, render);
        }
        Effect::Account(account::Effect::KvSet(mut request)) => {
            let output = ACCOUNT_STORE.set(&request.operation);
            resolve(core, &mut request, output, render);
        }
        Effect::Account(account::Effect::KvDelete(mut request)) => {
            let output = ACCOUNT_STORE.delete(&request.operation);
            resolve(core, &mut request, output, render);
        }
    }
}

fn resolve<Op, Output>(
    core: &Core,
    request: &mut Request<Op>,
    output: Output,
    render: WriteSignal<ViewModel>,
) where
    Op: Operation,
    Request<Op>: Resolvable<Output>,
{
    for effect in core.resolve(request, output).expect("should resolve") {
        process_effect(core, effect, render);
    }
}
