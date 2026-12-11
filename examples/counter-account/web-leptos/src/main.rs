// `#[component]` with a required prop derives `TypedBuilder`, which emits an
// empty enum.
#![allow(clippy::empty_enums)]

mod core;
mod kv;

use leptos::prelude::*;

use app::Event;

/// The UI of the account package.
///
/// The component knows only the types of the package. The host gives it the
/// view model of the package and a callback that wraps each event of the
/// package in an event of the host.
#[component]
fn account_view(view: Signal<account::ViewModel>, send: Callback<account::Event>) -> impl IntoView {
    // `Show` builds its children again only when the condition changes. Thus
    // the input keeps the focus while the user types.
    view! {
        <Show
            when=move || view.get().user.is_some()
            fallback=move || {
                view! {
                    <div class="field is-grouped is-grouped-centered">
                        <p class="control">
                            <input
                                class="input"
                                type="text"
                                placeholder="User name"
                                prop:value=move || view.get().input
                                on:input=move |event| {
                                    send.run(account::Event::UserName(event_target_value(&event)));
                                }
                            />
                        </p>
                        <p class="control">
                            <button
                                class="button is-link"
                                disabled=move || !view.get().can_sign_in
                                on:click=move |_| send.run(account::Event::SignIn)
                            >
                                {"Sign in"}
                            </button>
                        </p>
                    </div>
                }
            }
        >
            <div class="field is-grouped is-grouped-centered">
                <p class="control is-size-5">
                    {move || format!("Signed in as {}", view.get().user.unwrap_or_default())}
                </p>
                <p class="control">
                    <button class="button" on:click=move |_| send.run(account::Event::SignOut)>
                        {"Sign out"}
                    </button>
                </p>
            </div>
        </Show>
    }
}

#[component]
fn root_component() -> impl IntoView {
    let core = core::new();
    let (view, render) = signal(core.view());
    // The counter sends the start event of the account package to the
    // package, so the shell sends only one start event.
    let (event, set_event) = signal(Event::Start);

    Effect::new(move |_| {
        core::update(&core, event.get(), render);
    });

    let account = Signal::derive(move || view.get().account);
    let send_account = Callback::new(move |event| set_event.set(Event::Account(event)));

    view! {
        <>
            <section class="section has-text-centered">
                <p class="title">{"Crux Counter Account Example"}</p>
                <p class="is-size-5">{"Rust Core, Rust Shell (Leptos)"}</p>
            </section>
            <section class="container has-text-centered">
                <AccountView view=account send=send_account />
                <Show when=move || view.get().count.is_some()>
                    <p class="is-size-3">{move || view.get().count.unwrap_or_default()}</p>
                    <div class="buttons section is-centered">
                        <button
                            class="button is-primary is-warning"
                            on:click=move |_| set_event.set(Event::Decrement)
                        >
                            {"Decrement"}
                        </button>
                        <button
                            class="button is-primary is-danger"
                            on:click=move |_| set_event.set(Event::Increment)
                        >
                            {"Increment"}
                        </button>
                    </div>
                </Show>
            </section>
        </>
    }
}

fn main() {
    _ = console_log::init_with_level(log::Level::Debug);
    console_error_panic_hook::set_once();

    leptos::mount::mount_to_body(|| {
        view! { <RootComponent /> }
    });
}
