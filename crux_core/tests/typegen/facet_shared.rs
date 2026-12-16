// `#[derive(Facet)]` generates `unsafe` methods.
#![allow(clippy::unsafe_derive_deserialize)]

use crux_core::{
    Command,
    macros::{Operation, effect},
    render::RenderOperation,
};
use facet::Facet;
use serde::{Deserialize, Serialize};

#[derive(Facet)]
#[repr(C)]
pub enum Event {
    None,
}

#[derive(Facet)]
pub struct ViewModel;

#[derive(Operation, Facet, Debug, Clone, Serialize, Deserialize)]
#[operation(request, output = GetResult)]
pub struct Get {
    pub key: String,
}

#[derive(Operation, Facet, Debug, Clone, Serialize, Deserialize)]
#[operation(notify)]
pub struct Publish(pub Vec<u8>);

#[derive(Operation, Facet, Debug, Clone, Serialize, Deserialize)]
#[operation(stream, output = Message)]
pub struct Subscribe;

/// An operation whose output lives in a namespace of its own, which is what
/// the generated handler signature has to be able to name from inside the
/// module's own package.
#[derive(Operation, Facet, Debug, Clone, Serialize, Deserialize)]
#[operation(request, output = Presence)]
#[facet(facet_generate_attrs::namespace = "Kit")]
pub struct Probe;

#[derive(Facet, Debug, Clone, Serialize, Deserialize)]
#[repr(C)]
#[facet(facet_generate_attrs::namespace = "Kit")]
pub enum Presence {
    Present,
    Absent,
}

/// An operation that declares no kind, so the shell resolves it by hand.
#[derive(Facet, Debug, Clone, Serialize, Deserialize)]
pub struct Legacy {
    pub topic: String,
}

impl crux_core::capability::Operation for Legacy {
    type Output = Message;
}

#[derive(Facet, Debug, Clone, Serialize, Deserialize)]
pub struct Message {
    pub body: Vec<u8>,
}

#[derive(Facet, Debug, Clone, Serialize, Deserialize)]
#[repr(C)]
pub enum GetResult {
    Ok(Vec<u8>),
    Err(StoreError),
}

#[derive(Facet, Debug, Clone, Serialize, Deserialize)]
#[repr(C)]
pub enum StoreError {
    NotFound,
}

#[effect(facet_typegen)]
pub enum Effect {
    Render(RenderOperation),
    Get(Get),
    Publish(Publish),
    Subscribe(Subscribe),
    Probe(Probe),
    Legacy(Legacy),
}

#[derive(Default)]
pub struct App;

impl crux_core::App for App {
    type Event = Event;
    type Model = ();
    type ViewModel = ViewModel;
    type Effect = Effect;

    fn update(&self, _event: Event, _model: &mut Self::Model) -> Command<Effect, Event> {
        Command::done()
    }

    fn view(&self, _model: &Self::Model) -> Self::ViewModel {
        ViewModel
    }
}

#[derive(Facet)]
#[repr(C)]
pub enum OtherEvent {
    None,
}

#[derive(Facet)]
pub struct OtherViewModel;

/// A second app over the same effect, for checking that the recorded
/// [`AppMeta`](crux_core::type_generation::facet::AppMeta) is the first
/// one's.
#[derive(Default)]
pub struct OtherApp;

impl crux_core::App for OtherApp {
    type Event = OtherEvent;
    type Model = ();
    type ViewModel = OtherViewModel;
    type Effect = Effect;

    fn update(&self, _event: OtherEvent, _model: &mut Self::Model) -> Command<Effect, OtherEvent> {
        Command::done()
    }

    fn view(&self, _model: &Self::Model) -> Self::ViewModel {
        OtherViewModel
    }
}
