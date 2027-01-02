//! The host and the nested account package, through the host's `Core` and
//! bridge. The requests of the package cross the bridge inside the host's
//! `Account` variant, and each request id holds the flat variant index.

use app::{Effect, EffectFfi, Event, ViewModel, count_key};
use crux_core::{
    Core, EffectFFI,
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

fn bytes(text: &str) -> Vec<u8> {
    bincode::serialize(&ValueResult::Ok(Value::Bytes(text.as_bytes().to_vec()))).unwrap()
}

#[test]
fn variant_indices_are_flat() {
    // The three variants of the host, then the four variants of the package.
    assert_eq!(<Effect as EffectFFI>::VARIANT_COUNT, 7);
    let names: Vec<_> = (0..8).map(Effect::variant_name).collect();
    assert_eq!(
        names,
        [
            Some("Render"),
            Some("KvGet"),
            Some("KvSet"),
            Some("Account.Render"),
            Some("Account.KvGet"),
            Some("Account.KvSet"),
            Some("Account.KvDelete"),
            None,
        ]
    );
}

#[test]
fn start_crosses_the_bridge() {
    let bridge = Bridge::<app::App>::new(Core::default());

    // The package renders and reads the saved user.
    let event = bincode::serialize(&Event::Start).unwrap();
    let mut out = vec![];
    bridge
        .update(&event, &mut out)
        .expect("the event is processed");
    let mut sent = requests(&out);
    assert_eq!(sent.len(), 2);
    assert!(matches!(
        sent[0].effect,
        EffectFfi::Account(account::EffectFfi::Render(_))
    ));
    let request = sent.remove(1);
    let EffectFfi::Account(account::EffectFfi::KvGet(GetValue { ref key })) = request.effect else {
        panic!("expected the KvGet of the package");
    };
    assert_eq!(key, account::USER_KEY);
    // The flat index of `Account` → `KvGet`.
    assert_eq!(wire_value(request.id) >> 24, 4);

    // The package renders and sends `SignedIn`. The host translates it and
    // reads the count of the user.
    let mut out = vec![];
    bridge
        .resolve(request.id, &bytes("alice"), &mut out)
        .expect("the request of the package resolves");
    let mut sent = requests(&out);
    assert_eq!(sent.len(), 2);
    assert!(matches!(
        sent[0].effect,
        EffectFfi::Account(account::EffectFfi::Render(_))
    ));
    let request = sent.remove(1);
    let EffectFfi::KvGet(GetValue { ref key }) = request.effect else {
        panic!("expected the KvGet of the host");
    };
    assert_eq!(key, &count_key("alice"));
    // The flat index of the host's `KvGet`.
    assert_eq!(wire_value(request.id) >> 24, 1);

    // The host renders with its own `Render`.
    let mut out = vec![];
    bridge
        .resolve(request.id, &bytes("3"), &mut out)
        .expect("the request of the host resolves");
    let sent = requests(&out);
    assert_eq!(sent.len(), 1);
    assert!(matches!(sent[0].effect, EffectFfi::Render(_)));

    let mut view = vec![];
    bridge.view(&mut view).expect("the view serializes");
    let view: ViewModel = bincode::deserialize(&view).unwrap();
    assert_eq!(view.account.user.as_deref(), Some("alice"));
    assert_eq!(view.count.as_deref(), Some("3"));
}
