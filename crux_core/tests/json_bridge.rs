mod app {
    use crux_core::{
        Command,
        render::{RenderOperation, render},
    };
    use crux_http::{command::Http, protocol::HttpRequest};
    use crux_macros::effect;
    use serde::{Deserialize, Serialize};

    #[derive(Default)]
    pub struct App;

    #[derive(Serialize, Deserialize, Debug)]
    pub enum Event {
        Trigger,
        Get,
        /// Like `Get`, but settles without emitting a follow-up effect, so the
        /// request's registry slot is left free rather than immediately taken
        /// by the render that `Get` would cause.
        GetQuietly,
        Settle,
    }

    #[effect(facet_typegen)]
    pub enum Effect {
        Http(HttpRequest),
        Render(RenderOperation),
    }

    #[derive(Serialize, Deserialize)]
    pub struct ViewModel;
    impl crux_core::App for App {
        type Event = Event;
        type Model = ();
        type ViewModel = ViewModel;
        type Effect = Effect;

        fn update(&self, event: Event, _model: &mut Self::Model) -> Command<Effect, Event> {
            match event {
                Event::Trigger => render(),
                Event::Get => Http::get("http://example.com/")
                    .build()
                    .then_send(|_| Event::Trigger),
                Event::GetQuietly => Http::get("http://example.com/")
                    .build()
                    .then_send(|_| Event::Settle),
                Event::Settle => Command::done(),
            }
        }

        fn view(&self, _model: &Self::Model) -> Self::ViewModel {
            unimplemented!();
        }
    }
}

mod core {
    use crux_core::bridge::{Bridge as BridgeWithFormat, JsonFfiFormat};

    use crate::app::App;

    pub type Bridge = BridgeWithFormat<App, JsonFfiFormat>;
}

mod tests {
    use crate::app::EffectFfi;

    use super::core::Bridge;
    use crux_core::{
        Core,
        bridge::{EffectId, Request},
    };
    use crux_http::protocol::{HttpResponse, HttpResult};
    use serde_json::Value;

    #[test]
    fn event_effect_loop() {
        let bridge = Bridge::new(Core::default());
        let event = b"\"Trigger\"";

        let mut effects_bytes = vec![];

        bridge
            .update(event, &mut effects_bytes)
            .expect("event should process");

        let actual_value: Value = serde_json::from_slice(&effects_bytes).unwrap();

        let Value::Array(effect_vals) = actual_value else {
            panic!("Expected an array of requests")
        };

        let Value::Object(request) = &effect_vals[0] else {
            panic!("Expected request to be an object")
        };

        let Value::Number(id) = &request["id"] else {
            panic!("Expected id to be a number, got: {:?}", request["id"])
        };
        assert_eq!(id.as_u64().unwrap(), 0);

        let Value::Object(effect) = &request["effect"] else {
            panic!(
                "Expected effect to be an object, got: {:?}",
                request["effect"]
            )
        };

        let Value::Null = &effect["Render"] else {
            panic!("Expected effect to be a 'Render' variant, got: {effect:?}")
        };
    }

    #[test]
    fn unknown_event() {
        // Unknown
        let bridge = Bridge::new(Core::default());
        let event = b"\"Nopes\"";

        let mut effects_bytes = vec![];

        let result = bridge.update(event, &mut effects_bytes);

        let Err(error) = result else {
            panic!("Expected a DeserializeEvent error");
        };

        assert_eq!(
            error.to_string(),
            "could not deserialize event: unknown variant `Nopes`, expected one of `Trigger`, `Get`, `GetQuietly`, `Settle` at line 1 column 7"
        );
    }

    #[test]
    fn bad_bytes_event() {
        // Unknown
        let bridge = Bridge::new(Core::default());
        let event = b"123";

        let mut effects_bytes = vec![];

        let result = bridge.update(event, &mut effects_bytes);

        let Err(error) = result else {
            panic!("Expected a DeserializeEvent error");
        };

        assert_eq!(
            error.to_string(),
            "could not deserialize event: expected value at line 1 column 1"
        );
    }

    /// Every fire-and-forget request is issued the reserved id `0`, and
    /// nothing is stored for one — so the bridge can say what a shell
    /// resolving it actually did, rather than reporting a lookup miss.
    #[test]
    fn resolve_fire_and_forget() {
        let bridge = Bridge::new(Core::default());
        let event = b"\"Trigger\"";

        let mut effects_bytes = vec![];

        bridge
            .update(event, &mut effects_bytes)
            .expect("event should process");

        let mut effects: Vec<Request<EffectFfi>> =
            serde_json::from_slice(&effects_bytes).expect("to deserialise");

        let render = effects.remove(0);

        let mut effects_bytes = vec![];

        let value = b"\"Hi\"";

        assert_eq!(render.id, EffectId::NOTIFICATION);

        // Render does not expect a value!
        let result = bridge.resolve(render.id, value, &mut effects_bytes);

        let Err(error) = result else {
            panic!("expected an error");
        };

        assert_eq!(
            error.to_string(),
            "could not process response: Attempted to resolve a request that is not expected to be resolved."
        );
    }

    /// An id says which effect it belongs to, so a resolve for the wrong one
    /// is rejected before the bytes are even looked at.
    #[test]
    fn resolve_with_the_wrong_effect_variant() {
        let bridge = Bridge::new(Core::default());

        let http = request_http(&bridge);

        // The same request, relabelled as the `Render` variant.
        let mangled = EffectId::from(wire_value(http.id) | (1 << 24));

        let Err(error) = resolve_http(&bridge, mangled) else {
            panic!("expected resolving under the wrong effect to fail");
        };

        assert_message(
            &error.to_string(),
            &format!(
                "expects `Http` (variant 0), but response id {:#010x} carries `Render` (variant 1).",
                wire_value(mangled)
            ),
        );
    }

    /// So is a resolve claiming a kind the request was not issued with.
    #[test]
    fn resolve_with_the_wrong_kind_bit() {
        let bridge = Bridge::new(Core::default());

        let http = request_http(&bridge);

        // The same request, relabelled as a stream.
        let mangled = EffectId::from(wire_value(http.id) | (1 << 23));

        let Err(error) = resolve_http(&bridge, mangled) else {
            panic!("expected resolving with the wrong kind to fail");
        };

        assert_message(
            &error.to_string(),
            &format!(
                "expects the Request kind, but response id {:#010x} carries the Stream kind.",
                wire_value(mangled)
            ),
        );
    }

    /// An effect index the enum does not have cannot be one the bridge issued.
    #[test]
    fn resolve_with_an_effect_variant_that_does_not_exist() {
        let bridge = Bridge::new(Core::default());

        let http = request_http(&bridge);
        let mangled = EffectId::from(wire_value(http.id) | (9 << 24));

        let Err(error) = resolve_http(&bridge, mangled) else {
            panic!("expected resolving an unknown effect variant to fail");
        };

        assert_eq!(
            error.to_string(),
            format!(
                "could not process response: `json_bridge::app::Effect` has only 2 variants, but response id {:#010x} carries variant 9.",
                wire_value(mangled)
            )
        );
    }

    #[test]
    fn resolve_bad_value() {
        let bridge = Bridge::new(Core::default());
        let event = b"\"Get\"";

        let mut effects_bytes = vec![];

        bridge
            .update(event, &mut effects_bytes)
            .expect("event should process");

        let mut effects: Vec<Request<EffectFfi>> =
            serde_json::from_slice(&effects_bytes).expect("to deserialise");

        let http = effects.remove(0);

        let mut effects_bytes = vec![];

        let event = b"123";

        // Resolve HTTP with a bad value
        let result = bridge.resolve(http.id, event, &mut effects_bytes);

        let Err(error) = result else {
            panic!("expected an error");
        };

        assert_eq!(
            error.to_string(),
            "could not deserialize provided effect output: expected value at line 1 column 1"
        );
    }

    /// An id identifies one request for the lifetime of the bridge, and is never
    /// handed out again once that request has been resolved.
    ///
    /// Ids used to be slab indices, which the slab reused the moment a request
    /// completed. A shell that resolved an id twice — a retry, a race, a bug —
    /// would then resolve whichever *unrelated* request had inherited the slot,
    /// and if the two outputs happened to deserialize compatibly (two HTTP
    /// requests, say) it succeeded silently.
    #[test]
    fn ids_are_not_reused_after_a_request_resolves() {
        let bridge = Bridge::new(Core::default());

        let first = request_http(&bridge);
        resolve_http(&bridge, first.id).expect("first resolve should work");

        // The slot backing `first` is now free.
        let second = request_http(&bridge);

        assert_ne!(
            first.id, second.id,
            "a resolved request's id was handed out again"
        );
    }

    #[test]
    fn resolving_a_request_twice_is_an_error() {
        let bridge = Bridge::new(Core::default());

        let first = request_http(&bridge);
        resolve_http(&bridge, first.id).expect("first resolve should work");

        // A second request, which previously inherited `first`'s slot and so
        // received the duplicate resolve below.
        let _second = request_http(&bridge);

        let Err(error) = resolve_http(&bridge, first.id) else {
            panic!("expected resolving a completed request to fail");
        };

        assert_eq!(
            error.to_string(),
            format!(
                "could not process response: Request with id {} not found.",
                wire_value(first.id)
            )
        );
    }

    /// A wrong-effect or wrong-kind error names the outstanding request by its
    /// sequence, which this test has no way to read off the id, so check the
    /// message around it.
    fn assert_message(message: &str, rest: &str) {
        let prefix = "could not process response: Request ";
        assert!(
            message.starts_with(prefix) && message.ends_with(rest),
            "unexpected message: {message}"
        );
        let sequence = &message[prefix.len()..message.len() - rest.len()];
        assert!(
            sequence.trim_end().parse::<u32>().is_ok(),
            "unexpected message: {message}"
        );
    }

    /// The number an id crosses the bridge as, which is all a shell ever sees
    /// of it. Read off the serialized form, since the id keeps its layout to
    /// itself.
    fn wire_value(id: EffectId) -> u32 {
        serde_json::to_value(id)
            .ok()
            .and_then(|value| value.as_u64())
            .and_then(|number| u32::try_from(number).ok())
            .expect("an id should serialize as a u32")
    }

    fn request_http(bridge: &Bridge) -> Request<EffectFfi> {
        let mut effects_bytes = vec![];
        bridge
            .update(b"\"GetQuietly\"", &mut effects_bytes)
            .expect("event should process");

        let mut effects: Vec<Request<EffectFfi>> =
            serde_json::from_slice(&effects_bytes).expect("to deserialise");

        effects.remove(0)
    }

    fn resolve_http(
        bridge: &Bridge,
        id: EffectId,
    ) -> Result<(), crux_core::bridge::BridgeError<crux_core::bridge::JsonFfiFormat>> {
        let response = HttpResult::Ok(HttpResponse::ok().body("hello").build());
        let response = serde_json::to_vec(&response).expect("to serialise");

        let mut effects_bytes = vec![];
        bridge.resolve(id, &response, &mut effects_bytes)
    }
}

mod stream_app {
    use crux_core::{Command, capability::Operation, command::AbortHandle};
    use crux_macros::effect;
    use facet::Facet;
    use serde::{Deserialize, Serialize};

    #[allow(clippy::unsafe_derive_deserialize)]
    #[derive(Facet, Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
    pub struct Ticks;

    impl Operation for Ticks {
        type Output = u32;
    }

    #[effect(facet_typegen)]
    pub enum Effect {
        Ticks(Ticks),
    }

    #[derive(Serialize, Deserialize, Debug)]
    pub enum Event {
        Start,
        Stop,
        Tick,
    }

    #[derive(Default)]
    pub struct Model {
        ticks: Option<AbortHandle>,
    }

    #[derive(Default)]
    pub struct App;

    impl crux_core::App for App {
        type Event = Event;
        type Model = Model;
        type ViewModel = ();
        type Effect = Effect;

        fn update(&self, event: Event, model: &mut Model) -> Command<Effect, Event> {
            match event {
                Event::Start => {
                    let command = Command::stream_from_shell(Ticks).then_send(|_| Event::Tick);
                    model.ticks = Some(command.abort_handle());
                    command
                }
                Event::Stop => {
                    if let Some(ticks) = model.ticks.take() {
                        ticks.abort();
                    }
                    Command::done()
                }
                Event::Tick => Command::done(),
            }
        }

        fn view(&self, _model: &Model) {}
    }
}

mod stream_tests {
    use crux_core::{
        Core,
        bridge::{Bridge, BridgeError, EffectId, JsonFfiFormat, Request},
    };

    use crate::stream_app::{App, EffectFfi};

    type StreamBridge = Bridge<App, JsonFfiFormat>;

    fn start(bridge: &StreamBridge) -> EffectId {
        let mut requests_bytes = vec![];
        bridge
            .update(b"\"Start\"", &mut requests_bytes)
            .expect("event should process");

        let mut requests: Vec<Request<EffectFfi>> =
            serde_json::from_slice(&requests_bytes).expect("to deserialise");
        assert_eq!(requests.len(), 1);

        requests.remove(0).id
    }

    fn stop(bridge: &StreamBridge) {
        let mut requests_bytes = vec![];
        bridge
            .update(b"\"Stop\"", &mut requests_bytes)
            .expect("event should process");
    }

    fn tick(
        bridge: &StreamBridge,
        id: EffectId,
        item: &[u8],
    ) -> Result<Vec<Request<EffectFfi>>, BridgeError<JsonFfiFormat>> {
        let mut requests_bytes = vec![];
        bridge.resolve(id, item, &mut requests_bytes)?;

        Ok(serde_json::from_slice(&requests_bytes).expect("to deserialise"))
    }

    #[test]
    fn a_live_stream_delivers_items() {
        let bridge = StreamBridge::new(Core::default());
        let id = start(&bridge);

        for item in [b"1", b"2"] {
            let requests = tick(&bridge, id, item).expect("a live stream should take the item");
            assert!(requests.is_empty());
        }
    }

    #[test]
    fn a_late_item_for_a_stream_the_core_stopped_is_ignored() {
        let bridge = StreamBridge::new(Core::default());
        let id = start(&bridge);
        stop(&bridge);

        for _ in 0..2 {
            let requests = tick(&bridge, id, b"1").expect("a late stream item should be ignored");
            assert!(requests.is_empty());
        }
    }

    #[test]
    fn a_malformed_item_for_a_live_stream_is_an_error() {
        let bridge = StreamBridge::new(Core::default());
        let id = start(&bridge);

        let Err(error) = tick(&bridge, id, b"\"not a number\"") else {
            panic!("expected a malformed item to fail");
        };

        assert!(
            matches!(error, BridgeError::DeserializeOutput(_)),
            "{error}"
        );
    }

    #[test]
    fn a_malformed_item_for_a_stream_the_core_stopped_is_an_error() {
        let bridge = StreamBridge::new(Core::default());
        let id = start(&bridge);
        stop(&bridge);

        let Err(error) = tick(&bridge, id, b"\"not a number\"") else {
            panic!("expected a malformed item to fail");
        };

        assert!(
            matches!(error, BridgeError::DeserializeOutput(_)),
            "{error}"
        );
    }
}

mod core_stream_tests {
    use crux_core::{Core, ResolveError};

    use crate::stream_app::{App, Effect, Event};

    #[test]
    fn resolving_a_stream_the_app_stopped_is_an_error_not_a_panic() {
        let core: Core<App> = Core::default();
        let mut effects = core.process_event(Event::Start);
        assert_eq!(effects.len(), 1);
        let Effect::Ticks(mut request) = effects.remove(0);

        let effects = core
            .resolve(&mut request, 1)
            .expect("a live stream should take the item");
        assert!(effects.is_empty());

        assert!(core.process_event(Event::Stop).is_empty());

        // The app can stop reading a stream at any time, so a late item is an
        // error the handler can act on, in debug builds too.
        let result = core.resolve(&mut request, 2);
        assert!(matches!(result, Err(ResolveError::FinishedMany)));
    }
}
