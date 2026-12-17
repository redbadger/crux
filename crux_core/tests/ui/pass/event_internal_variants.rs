//! `#[event]` derives `Facet`, `Serialize` and `Deserialize`, and an
//! `#[event(internal)]` variant can hold a type that implements none of them.
//! A derive that does not read serde or facet attributes works above or below
//! the macro.

use crux_core::macros::event;

/// A capability result. It implements neither `Facet` nor `serde`.
#[derive(Debug, Clone)]
pub struct SaveResult(Result<(), String>);

#[derive(Debug)]
#[event]
#[derive(Clone)]
pub enum Event {
    Increment,
    Rename { name: String },
    #[event(internal)]
    Saved(SaveResult),
    #[event(internal)]
    Loaded { result: SaveResult },
}

fn main() {
    let json = serde_json::to_string(&Event::Rename {
        name: "count".to_string(),
    })
    .unwrap();
    let _: Event = serde_json::from_str(&json).unwrap();

    // The bridge cannot deserialize an internal variant.
    assert!(serde_json::from_str::<Event>(r#"{"Saved":null}"#).is_err());

    let _ = <Event as facet::Facet>::SHAPE;
    let _ = Event::Increment.clone();
    let _ = Event::Saved(SaveResult(Ok(())));
    let _ = Event::Loaded {
        result: SaveResult(Err(String::new())),
    };
}
