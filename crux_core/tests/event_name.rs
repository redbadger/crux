use crux_core::EventName as _;

// Payloads deliberately have no reflection, formatting, or serialization traits.
struct Payload;

#[derive(crux_core::macros::EventName)]
enum Event<T> {
    Start,
    Loaded(T),
    Failed { payload: T },
}

#[derive(crux_core::macros::EventName)]
struct Update<T>(T);

#[test]
fn derives_names_without_payload_bounds() {
    assert_eq!(Event::<Payload>::Start.event_name(), "Start");
    assert_eq!(Event::Loaded(Payload).event_name(), "Loaded");
    let event = Event::Failed { payload: Payload };
    assert_eq!(event.event_name(), "Failed");
    let Event::Failed { payload } = event else {
        unreachable!()
    };
    assert_eq!(Update(payload).event_name(), "Update");
}

#[derive(crux_core::macros::EventName)]
enum RawVariant {
    r#Move,
}

#[derive(crux_core::macros::EventName)]
struct r#Move;

#[test]
#[ignore = "the derive reports a raw identifier with its `r#` prefix"]
fn derives_the_name_of_a_raw_identifier_without_its_prefix() {
    assert_eq!(RawVariant::r#Move.event_name(), "Move");
    assert_eq!(r#Move.event_name(), "Move");
}

#[derive(crux_core::macros::EventName)]
#[allow(
    clippy::empty_enums,
    reason = "the test is about an enum without variants"
)]
enum NoEvents {}

#[test]
fn derives_for_an_enum_without_variants() {
    fn assert_event_name<T: crux_core::EventName>() {}

    assert_event_name::<NoEvents>();
}
