//! The account package runs standalone, through its own `Core` and bridge.
//! Its requests carry its own `EffectFfi`, and each request id holds the
//! package's own variant index.

use account::{EffectFfi, Event, USER_KEY, ViewModel};
use crux_core::{
    Core,
    bridge::{Bridge, EffectId, Request},
};
use crux_kv::{
    Value,
    operation::{GetValue, ValueResult},
};

fn wire_value(id: EffectId) -> u32 {
    let bytes = bincode::serialize(&id).expect("an id serializes");
    bincode::deserialize(&bytes).expect("an id is a u32 on the wire")
}

fn requests(bytes: &[u8]) -> Vec<Request<EffectFfi>> {
    bincode::deserialize(bytes).expect("the bridge sends requests")
}

#[test]
fn the_package_runs_standalone() {
    let bridge = Bridge::<account::App>::new(Core::default());

    let event = bincode::serialize(&Event::Start).unwrap();
    let mut out = vec![];
    bridge
        .update(&event, &mut out)
        .expect("the event is processed");

    let mut sent = requests(&out);
    assert_eq!(sent.len(), 2);
    assert!(matches!(sent[0].effect, EffectFfi::Render(_)));
    let request = sent.remove(1);
    let EffectFfi::KvGet(GetValue { ref key }) = request.effect else {
        panic!("expected a KvGet request");
    };
    assert_eq!(key, USER_KEY);
    // `KvGet` is variant 1 of the package.
    assert_eq!(wire_value(request.id) >> 24, 1);

    let saved = bincode::serialize(&ValueResult::Ok(Value::Bytes(b"alice".to_vec()))).unwrap();
    let mut out = vec![];
    bridge
        .resolve(request.id, &saved, &mut out)
        .expect("the request resolves");

    // The render is the package's own `Render`, with no host variant around
    // it. The package also sends `SignedIn` to itself, and ignores it, so
    // the render is the only request.
    let sent = requests(&out);
    assert_eq!(sent.len(), 1);
    assert!(matches!(sent[0].effect, EffectFfi::Render(_)));

    let mut view = vec![];
    bridge.view(&mut view).expect("the view serializes");
    let view: ViewModel = bincode::deserialize(&view).unwrap();
    assert_eq!(
        view,
        ViewModel {
            input: String::new(),
            user: Some("alice".to_string()),
            can_sign_in: false,
        }
    );
}
