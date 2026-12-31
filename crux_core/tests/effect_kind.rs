use crux_core::{Effect as _, OperationKind, Request, RequestHandle, capability::Operation};

struct Op;

impl Operation for Op {
    type Output = ();
}

#[crux_core::macros::effect]
enum Effect {
    AppChosenName(Op),
}

#[test]
fn generated_effect_exposes_handle_kind_without_static_operation_kind() {
    for (handle, expected) in [
        (RequestHandle::Never, OperationKind::Notify),
        (
            RequestHandle::Once(Box::new(|()| {})),
            OperationKind::Request,
        ),
        (
            RequestHandle::Many(Box::new(|()| Ok(()))),
            OperationKind::Stream,
        ),
    ] {
        let effect = Effect::AppChosenName(Request {
            operation: Op,
            handle,
        });
        assert_eq!(effect.kind(), expected);
        assert_eq!(effect.name(), "AppChosenName");
    }
}

mod with_a_raw_variant {
    #[crux_core::macros::effect]
    pub enum Effect {
        r#Move(super::Op),
    }
}

#[test]
#[ignore = "the macro reports a raw identifier with its `r#` prefix"]
fn generated_effect_name_of_a_raw_identifier_has_no_prefix() {
    let effect = with_a_raw_variant::Effect::r#Move(Request {
        operation: Op,
        handle: RequestHandle::Never,
    });

    assert_eq!(effect.name(), "Move");
}

#[allow(
    clippy::empty_enums,
    reason = "the test is about an enum without variants"
)]
mod without_variants {
    #[crux_core::macros::effect]
    pub enum Effect {}
}

#[test]
fn generates_effect_for_an_enum_without_variants() {
    fn assert_effect<T: crux_core::Effect>() {}

    assert_effect::<without_variants::Effect>();
}
