//! The `CoreFfi` that `crux_core::ffi!` writes.

use shared::CoreFfi;

#[test]
fn resolve_returns_an_error_for_an_unknown_request() {
    let core = CoreFfi::new();

    let error = core.resolve(4242, &[]).unwrap_err();

    assert_eq!(
        error,
        "could not process response: Request with id 4242 not found."
    );
}

#[test]
fn update_returns_an_error_for_an_unknown_event() {
    let core = CoreFfi::new();

    let error = core.update(&[9, 0, 0, 0]).unwrap_err();

    assert!(
        error.starts_with("could not deserialize event:"),
        "unexpected error: {error}"
    );
}
