#![expect(
    clippy::too_many_lines,
    reason = "snapshot tests embed full macro expansion"
)]

use quote::format_ident;
use syn::parse_quote;

use crate::pretty_print;

use super::macro_impl::*;

#[test]
#[should_panic(expected = "Unexpected attribute: typo, did you mean facet_typegen?")]
fn bad_args() {
    let args = Some(format_ident!("typo"));
    let input = parse_quote! {
        pub enum Effect {
            Render(RenderOperation),
        }
    };

    effect_impl(args, input);
}

/// The bridge packs the effect's variant index into 8 bits of the request id.
fn effect_with_variants(count: usize) -> syn::ItemEnum {
    let variants = (0..count)
        .map(|i| format!("V{i}(Op{i})"))
        .collect::<Vec<_>>()
        .join(",");

    syn::parse_str(&format!("pub enum Effect {{ {variants} }}")).expect("should parse")
}

#[test]
fn the_largest_effect_enum_the_id_can_describe() {
    let actual = effect_impl(
        Some(format_ident!("facet_typegen")),
        effect_with_variants(super::macro_impl::MAX_VARIANTS),
    );

    let actual = pretty_print(&actual);

    assert!(actual.contains("const VARIANT_COUNT: u16 = 256u16;"));
    assert!(actual.contains("Effect::V255(_) => 255u8,"));
    // The index-to-name direction, which is all an error about a request id
    // has to go on.
    assert!(actual.contains("255u8 => Some(\"V255\"),"));
}

#[test]
#[should_panic(
    expected = "an effect enum can have at most 256 variants, because the bridge packs the variant index into 8 bits of the request id, but `Effect` has 257"
)]
fn too_many_variants() {
    effect_impl(
        Some(format_ident!("facet_typegen")),
        effect_with_variants(super::macro_impl::MAX_VARIANTS + 1),
    );
}

#[test]
#[should_panic(
    expected = "`#[effect(typegen)]` (serde type generation) was removed in crux_core 0.21; use `#[effect(facet_typegen)]`"
)]
fn typegen_was_removed() {
    let args = Some(format_ident!("typegen"));
    let input = parse_quote! {
        pub enum Effect {
            Render(RenderOperation),
        }
    };

    effect_impl(args, input);
}

#[test]
fn single_with_facet_typegen() {
    let args = Some(format_ident!("facet_typegen"));
    let input = parse_quote! {
        pub enum Effect {
            Render(RenderOperation),
        }
    };

    let actual = effect_impl(args, input);

    insta::assert_snapshot!(pretty_print(&actual), @r#"
    pub enum Effect {
        Render(::crux_core::Request<RenderOperation>),
    }
    #[derive(::serde::Serialize, ::serde::Deserialize)]
    #[serde(rename = "Effect")]
    #[cfg_attr(
        feature = "facet_typegen",
        derive(::facet::Facet),
        facet(rename = "Effect"),
        repr(C)
    )]
    pub enum EffectFfi {
        Render(RenderOperation),
    }
    impl crux_core::Effect for Effect {}
    impl crux_core::EffectFFI for Effect {
        type Ffi = EffectFfi;
        const VARIANT_COUNT: u16 = 1u16;
        fn variant_index(&self) -> u8 {
            match self {
                Effect::Render(_) => 0u8,
            }
        }
        fn variant_name(index: u8) -> Option<&'static str> {
            match index {
                0u8 => Some("Render"),
                _ => None,
            }
        }
        fn serialize<T: ::crux_core::bridge::FfiFormat>(
            self,
        ) -> (Self::Ffi, ::crux_core::bridge::ResolveSerialized<T>) {
            match self {
                Effect::Render(request) => request.serialize(EffectFfi::Render),
            }
        }
    }
    impl From<::crux_core::Request<RenderOperation>> for Effect {
        fn from(value: ::crux_core::Request<RenderOperation>) -> Self {
            Self::Render(value)
        }
    }
    impl TryFrom<Effect> for ::crux_core::Request<RenderOperation> {
        type Error = Effect;
        fn try_from(value: Effect) -> Result<Self, Self::Error> {
            if let Effect::Render(value) = value { Ok(value) } else { Err(value) }
        }
    }
    impl Effect {
        pub fn is_render(&self) -> bool {
            if let Effect::Render(_) = self { true } else { false }
        }
        pub fn into_render(self) -> Option<::crux_core::Request<RenderOperation>> {
            if let Effect::Render(request) = self { Some(request) } else { None }
        }
    }
    ::crux_core::__crux_core_testing_items! {
        impl Effect { #[doc(hidden)] #[track_caller] pub fn expect_render(self) ->
        ::crux_core::Request < RenderOperation > { match self { Effect::Render(request) =>
        request, effect => { let actual = match & effect { Effect::Render(_) => "Render", };
        panic!("expected {} effect, got {actual}", "Render") } } } }
    }
    ::crux_core::__crux_core_testing_items! {
        #[doc(hidden)] pub trait EffectTestExt < Event > where Event : ::core::marker::Send +
        'static, { fn expect_render(& mut self) -> & mut Self; fn expect_render_with < F > (&
        mut self, f : F) -> & mut Self where F : ::core::ops::FnOnce(& RenderOperation); fn
        expect_only_render(& mut self); fn expect_only_render_with < F > (& mut self, f : F)
        where F : ::core::ops::FnOnce(& RenderOperation); fn resolve_render < F > (& mut
        self, f : F) -> & mut Self where F : ::core::ops::FnOnce(& RenderOperation) -> <
        RenderOperation as ::crux_core::capability::Operation > ::Output; fn then_event < F >
        (& mut self, f : F) -> & mut Self where F : ::core::ops::FnOnce(& Event); }
        #[doc(hidden)] impl < Event > EffectTestExt < Event > for ::crux_core::Command <
        Effect, Event > where Event : ::core::marker::Send + 'static, { #[track_caller] fn
        expect_render(& mut self) -> & mut Self { let effect = self.effects().next()
        .unwrap_or_else(|| panic!("expected Render effect but no more effects remain")); let
        _ = effect.expect_render(); self } #[track_caller] fn expect_render_with < F > (& mut
        self, f : F) -> & mut Self where F : ::core::ops::FnOnce(& RenderOperation), { let
        effect = self.effects().next().unwrap_or_else(||
        panic!("expected Render effect but no more effects remain")); let req = effect
        .expect_render(); f(& req.operation); self } #[track_caller] fn expect_only_render(&
        mut self) { let effect = self.effects().next().unwrap_or_else(||
        panic!("expected Render effect but no more effects remain")); let _ = effect
        .expect_render(); let remaining_effects = self.effects().count(); let
        remaining_events = self.events().count(); assert!(remaining_effects +
        remaining_events == 0,
        "expected command to be done, found {remaining_effects} effects and {remaining_events} events",);
        } #[track_caller] fn expect_only_render_with < F > (& mut self, f : F) where F :
        ::core::ops::FnOnce(& RenderOperation), { let effect = self.effects().next()
        .unwrap_or_else(|| panic!("expected Render effect but no more effects remain")); let
        req = effect.expect_render(); f(& req.operation); let remaining_effects = self
        .effects().count(); let remaining_events = self.events().count();
        assert!(remaining_effects + remaining_events == 0,
        "expected command to be done, found {remaining_effects} effects and {remaining_events} events",);
        } #[track_caller] fn resolve_render < F > (& mut self, f : F) -> & mut Self where F :
        ::core::ops::FnOnce(& RenderOperation) -> < RenderOperation as
        ::crux_core::capability::Operation > ::Output, { let effect = self.effects().next()
        .unwrap_or_else(|| panic!("expected Render effect but no more effects remain")); let
        mut req = effect.expect_render(); let output = f(& req.operation); req
        .resolve(output).expect("resolve failed"); self } #[track_caller] fn then_event < F >
        (& mut self, f : F) -> & mut Self where F : ::core::ops::FnOnce(& Event), { let ev =
        self.events().next().unwrap_or_else(|| panic!("expected an event but got none")); f(&
        ev); self } }
    }
    #[cfg(feature = "facet_typegen")]
    impl ::crux_core::type_generation::facet::Export for Effect {
        fn register_types(
            generator: &mut ::crux_core::type_generation::facet::TypeRegistry,
        ) -> Result<
            &mut ::crux_core::type_generation::facet::TypeRegistry,
            ::crux_core::type_generation::facet::TypeGenError,
        > {
            use ::crux_core::capability::Operation;
            let generator = generator
                .register_in_namespace_of::<
                    EffectFfi,
                >(|generator| {
                    let generator = <RenderOperation>::register_types_facet(generator)
                        .map_err(|err| ::crux_core::type_generation::facet::TypeGenError::Generation(
                            err.to_string(),
                        ))?;
                    Ok(generator)
                })?;
            generator
                .register_type::<EffectFfi>()
                .map_err(|err| ::crux_core::type_generation::facet::TypeGenError::Generation(
                    err.to_string(),
                ))?
                .register_type::<::crux_core::bridge::Request<EffectFfi>>()
                .map_err(|err| ::crux_core::type_generation::facet::TypeGenError::Generation(
                    err.to_string(),
                ))?
                .register_type::<::crux_core::bridge::Requests<EffectFfi>>()
                .map_err(|err| ::crux_core::type_generation::facet::TypeGenError::Generation(
                    err.to_string(),
                ))?;
            generator
                .register_effect::<EffectFfi>()?
                .variant::<RenderOperation>("Render")?
                .finish();
            Ok(generator)
        }
    }
    "#);
}

#[test]
fn single_facet_typegen_with_new_name() {
    let args = Some(format_ident!("facet_typegen"));
    let input = parse_quote! {
        pub enum MyEffect {
            Render(RenderOperation),
        }
    };

    let actual = effect_impl(args, input);

    insta::assert_snapshot!(pretty_print(&actual), @r#"
    pub enum MyEffect {
        Render(::crux_core::Request<RenderOperation>),
    }
    #[derive(::serde::Serialize, ::serde::Deserialize)]
    #[serde(rename = "MyEffect")]
    #[cfg_attr(
        feature = "facet_typegen",
        derive(::facet::Facet),
        facet(rename = "MyEffect"),
        repr(C)
    )]
    pub enum MyEffectFfi {
        Render(RenderOperation),
    }
    impl crux_core::Effect for MyEffect {}
    impl crux_core::EffectFFI for MyEffect {
        type Ffi = MyEffectFfi;
        const VARIANT_COUNT: u16 = 1u16;
        fn variant_index(&self) -> u8 {
            match self {
                MyEffect::Render(_) => 0u8,
            }
        }
        fn variant_name(index: u8) -> Option<&'static str> {
            match index {
                0u8 => Some("Render"),
                _ => None,
            }
        }
        fn serialize<T: ::crux_core::bridge::FfiFormat>(
            self,
        ) -> (Self::Ffi, ::crux_core::bridge::ResolveSerialized<T>) {
            match self {
                MyEffect::Render(request) => request.serialize(MyEffectFfi::Render),
            }
        }
    }
    impl From<::crux_core::Request<RenderOperation>> for MyEffect {
        fn from(value: ::crux_core::Request<RenderOperation>) -> Self {
            Self::Render(value)
        }
    }
    impl TryFrom<MyEffect> for ::crux_core::Request<RenderOperation> {
        type Error = MyEffect;
        fn try_from(value: MyEffect) -> Result<Self, Self::Error> {
            if let MyEffect::Render(value) = value { Ok(value) } else { Err(value) }
        }
    }
    impl MyEffect {
        pub fn is_render(&self) -> bool {
            if let MyEffect::Render(_) = self { true } else { false }
        }
        pub fn into_render(self) -> Option<::crux_core::Request<RenderOperation>> {
            if let MyEffect::Render(request) = self { Some(request) } else { None }
        }
    }
    ::crux_core::__crux_core_testing_items! {
        impl MyEffect { #[doc(hidden)] #[track_caller] pub fn expect_render(self) ->
        ::crux_core::Request < RenderOperation > { match self { MyEffect::Render(request) =>
        request, effect => { let actual = match & effect { MyEffect::Render(_) => "Render",
        }; panic!("expected {} effect, got {actual}", "Render") } } } }
    }
    ::crux_core::__crux_core_testing_items! {
        #[doc(hidden)] pub trait MyEffectTestExt < Event > where Event : ::core::marker::Send
        + 'static, { fn expect_render(& mut self) -> & mut Self; fn expect_render_with < F >
        (& mut self, f : F) -> & mut Self where F : ::core::ops::FnOnce(& RenderOperation);
        fn expect_only_render(& mut self); fn expect_only_render_with < F > (& mut self, f :
        F) where F : ::core::ops::FnOnce(& RenderOperation); fn resolve_render < F > (& mut
        self, f : F) -> & mut Self where F : ::core::ops::FnOnce(& RenderOperation) -> <
        RenderOperation as ::crux_core::capability::Operation > ::Output; fn then_event < F >
        (& mut self, f : F) -> & mut Self where F : ::core::ops::FnOnce(& Event); }
        #[doc(hidden)] impl < Event > MyEffectTestExt < Event > for ::crux_core::Command <
        MyEffect, Event > where Event : ::core::marker::Send + 'static, { #[track_caller] fn
        expect_render(& mut self) -> & mut Self { let effect = self.effects().next()
        .unwrap_or_else(|| panic!("expected Render effect but no more effects remain")); let
        _ = effect.expect_render(); self } #[track_caller] fn expect_render_with < F > (& mut
        self, f : F) -> & mut Self where F : ::core::ops::FnOnce(& RenderOperation), { let
        effect = self.effects().next().unwrap_or_else(||
        panic!("expected Render effect but no more effects remain")); let req = effect
        .expect_render(); f(& req.operation); self } #[track_caller] fn expect_only_render(&
        mut self) { let effect = self.effects().next().unwrap_or_else(||
        panic!("expected Render effect but no more effects remain")); let _ = effect
        .expect_render(); let remaining_effects = self.effects().count(); let
        remaining_events = self.events().count(); assert!(remaining_effects +
        remaining_events == 0,
        "expected command to be done, found {remaining_effects} effects and {remaining_events} events",);
        } #[track_caller] fn expect_only_render_with < F > (& mut self, f : F) where F :
        ::core::ops::FnOnce(& RenderOperation), { let effect = self.effects().next()
        .unwrap_or_else(|| panic!("expected Render effect but no more effects remain")); let
        req = effect.expect_render(); f(& req.operation); let remaining_effects = self
        .effects().count(); let remaining_events = self.events().count();
        assert!(remaining_effects + remaining_events == 0,
        "expected command to be done, found {remaining_effects} effects and {remaining_events} events",);
        } #[track_caller] fn resolve_render < F > (& mut self, f : F) -> & mut Self where F :
        ::core::ops::FnOnce(& RenderOperation) -> < RenderOperation as
        ::crux_core::capability::Operation > ::Output, { let effect = self.effects().next()
        .unwrap_or_else(|| panic!("expected Render effect but no more effects remain")); let
        mut req = effect.expect_render(); let output = f(& req.operation); req
        .resolve(output).expect("resolve failed"); self } #[track_caller] fn then_event < F >
        (& mut self, f : F) -> & mut Self where F : ::core::ops::FnOnce(& Event), { let ev =
        self.events().next().unwrap_or_else(|| panic!("expected an event but got none")); f(&
        ev); self } }
    }
    #[cfg(feature = "facet_typegen")]
    impl ::crux_core::type_generation::facet::Export for MyEffect {
        fn register_types(
            generator: &mut ::crux_core::type_generation::facet::TypeRegistry,
        ) -> Result<
            &mut ::crux_core::type_generation::facet::TypeRegistry,
            ::crux_core::type_generation::facet::TypeGenError,
        > {
            use ::crux_core::capability::Operation;
            let generator = generator
                .register_in_namespace_of::<
                    MyEffectFfi,
                >(|generator| {
                    let generator = <RenderOperation>::register_types_facet(generator)
                        .map_err(|err| ::crux_core::type_generation::facet::TypeGenError::Generation(
                            err.to_string(),
                        ))?;
                    Ok(generator)
                })?;
            generator
                .register_type::<MyEffectFfi>()
                .map_err(|err| ::crux_core::type_generation::facet::TypeGenError::Generation(
                    err.to_string(),
                ))?
                .register_type::<::crux_core::bridge::Request<MyEffectFfi>>()
                .map_err(|err| ::crux_core::type_generation::facet::TypeGenError::Generation(
                    err.to_string(),
                ))?
                .register_type::<::crux_core::bridge::Requests<MyEffectFfi>>()
                .map_err(|err| ::crux_core::type_generation::facet::TypeGenError::Generation(
                    err.to_string(),
                ))?;
            generator
                .register_effect::<MyEffectFfi>()?
                .variant::<RenderOperation>("Render")?
                .finish();
            Ok(generator)
        }
    }
    "#);
}

#[test]
fn single_without_typegen() {
    let input = parse_quote! {
        pub enum Effect {
            Render(RenderOperation),
        }
    };

    let actual = effect_impl(None, input);

    insta::assert_snapshot!(pretty_print(&actual), @r#"
    pub enum Effect {
        Render(::crux_core::Request<RenderOperation>),
    }
    impl crux_core::Effect for Effect {}
    impl From<::crux_core::Request<RenderOperation>> for Effect {
        fn from(value: ::crux_core::Request<RenderOperation>) -> Self {
            Self::Render(value)
        }
    }
    impl TryFrom<Effect> for ::crux_core::Request<RenderOperation> {
        type Error = Effect;
        fn try_from(value: Effect) -> Result<Self, Self::Error> {
            if let Effect::Render(value) = value { Ok(value) } else { Err(value) }
        }
    }
    impl Effect {
        pub fn is_render(&self) -> bool {
            if let Effect::Render(_) = self { true } else { false }
        }
        pub fn into_render(self) -> Option<::crux_core::Request<RenderOperation>> {
            if let Effect::Render(request) = self { Some(request) } else { None }
        }
    }
    ::crux_core::__crux_core_testing_items! {
        impl Effect { #[doc(hidden)] #[track_caller] pub fn expect_render(self) ->
        ::crux_core::Request < RenderOperation > { match self { Effect::Render(request) =>
        request, effect => { let actual = match & effect { Effect::Render(_) => "Render", };
        panic!("expected {} effect, got {actual}", "Render") } } } }
    }
    ::crux_core::__crux_core_testing_items! {
        #[doc(hidden)] pub trait EffectTestExt < Event > where Event : ::core::marker::Send +
        'static, { fn expect_render(& mut self) -> & mut Self; fn expect_render_with < F > (&
        mut self, f : F) -> & mut Self where F : ::core::ops::FnOnce(& RenderOperation); fn
        expect_only_render(& mut self); fn expect_only_render_with < F > (& mut self, f : F)
        where F : ::core::ops::FnOnce(& RenderOperation); fn resolve_render < F > (& mut
        self, f : F) -> & mut Self where F : ::core::ops::FnOnce(& RenderOperation) -> <
        RenderOperation as ::crux_core::capability::Operation > ::Output; fn then_event < F >
        (& mut self, f : F) -> & mut Self where F : ::core::ops::FnOnce(& Event); }
        #[doc(hidden)] impl < Event > EffectTestExt < Event > for ::crux_core::Command <
        Effect, Event > where Event : ::core::marker::Send + 'static, { #[track_caller] fn
        expect_render(& mut self) -> & mut Self { let effect = self.effects().next()
        .unwrap_or_else(|| panic!("expected Render effect but no more effects remain")); let
        _ = effect.expect_render(); self } #[track_caller] fn expect_render_with < F > (& mut
        self, f : F) -> & mut Self where F : ::core::ops::FnOnce(& RenderOperation), { let
        effect = self.effects().next().unwrap_or_else(||
        panic!("expected Render effect but no more effects remain")); let req = effect
        .expect_render(); f(& req.operation); self } #[track_caller] fn expect_only_render(&
        mut self) { let effect = self.effects().next().unwrap_or_else(||
        panic!("expected Render effect but no more effects remain")); let _ = effect
        .expect_render(); let remaining_effects = self.effects().count(); let
        remaining_events = self.events().count(); assert!(remaining_effects +
        remaining_events == 0,
        "expected command to be done, found {remaining_effects} effects and {remaining_events} events",);
        } #[track_caller] fn expect_only_render_with < F > (& mut self, f : F) where F :
        ::core::ops::FnOnce(& RenderOperation), { let effect = self.effects().next()
        .unwrap_or_else(|| panic!("expected Render effect but no more effects remain")); let
        req = effect.expect_render(); f(& req.operation); let remaining_effects = self
        .effects().count(); let remaining_events = self.events().count();
        assert!(remaining_effects + remaining_events == 0,
        "expected command to be done, found {remaining_effects} effects and {remaining_events} events",);
        } #[track_caller] fn resolve_render < F > (& mut self, f : F) -> & mut Self where F :
        ::core::ops::FnOnce(& RenderOperation) -> < RenderOperation as
        ::crux_core::capability::Operation > ::Output, { let effect = self.effects().next()
        .unwrap_or_else(|| panic!("expected Render effect but no more effects remain")); let
        mut req = effect.expect_render(); let output = f(& req.operation); req
        .resolve(output).expect("resolve failed"); self } #[track_caller] fn then_event < F >
        (& mut self, f : F) -> & mut Self where F : ::core::ops::FnOnce(& Event), { let ev =
        self.events().next().unwrap_or_else(|| panic!("expected an event but got none")); f(&
        ev); self } }
    }
    "#);
}

#[allow(clippy::too_many_lines)]
#[test]
fn multiple_with_facet_typegen() {
    let args = Some(format_ident!("facet_typegen"));
    let input = parse_quote! {
        pub enum Effect {
            Render(RenderOperation),
            Http(HttpRequest),
        }
    };

    let actual = effect_impl(args, input);

    insta::assert_snapshot!(pretty_print(&actual), @r#"
    pub enum Effect {
        Render(::crux_core::Request<RenderOperation>),
        Http(::crux_core::Request<HttpRequest>),
    }
    #[derive(::serde::Serialize, ::serde::Deserialize)]
    #[serde(rename = "Effect")]
    #[cfg_attr(
        feature = "facet_typegen",
        derive(::facet::Facet),
        facet(rename = "Effect"),
        repr(C)
    )]
    pub enum EffectFfi {
        Render(RenderOperation),
        Http(HttpRequest),
    }
    impl crux_core::Effect for Effect {}
    impl crux_core::EffectFFI for Effect {
        type Ffi = EffectFfi;
        const VARIANT_COUNT: u16 = 2u16;
        fn variant_index(&self) -> u8 {
            match self {
                Effect::Render(_) => 0u8,
                Effect::Http(_) => 1u8,
            }
        }
        fn variant_name(index: u8) -> Option<&'static str> {
            match index {
                0u8 => Some("Render"),
                1u8 => Some("Http"),
                _ => None,
            }
        }
        fn serialize<T: ::crux_core::bridge::FfiFormat>(
            self,
        ) -> (Self::Ffi, ::crux_core::bridge::ResolveSerialized<T>) {
            match self {
                Effect::Render(request) => request.serialize(EffectFfi::Render),
                Effect::Http(request) => request.serialize(EffectFfi::Http),
            }
        }
    }
    impl From<::crux_core::Request<RenderOperation>> for Effect {
        fn from(value: ::crux_core::Request<RenderOperation>) -> Self {
            Self::Render(value)
        }
    }
    impl TryFrom<Effect> for ::crux_core::Request<RenderOperation> {
        type Error = Effect;
        fn try_from(value: Effect) -> Result<Self, Self::Error> {
            if let Effect::Render(value) = value { Ok(value) } else { Err(value) }
        }
    }
    impl From<::crux_core::Request<HttpRequest>> for Effect {
        fn from(value: ::crux_core::Request<HttpRequest>) -> Self {
            Self::Http(value)
        }
    }
    impl TryFrom<Effect> for ::crux_core::Request<HttpRequest> {
        type Error = Effect;
        fn try_from(value: Effect) -> Result<Self, Self::Error> {
            if let Effect::Http(value) = value { Ok(value) } else { Err(value) }
        }
    }
    impl Effect {
        pub fn is_render(&self) -> bool {
            if let Effect::Render(_) = self { true } else { false }
        }
        pub fn into_render(self) -> Option<::crux_core::Request<RenderOperation>> {
            if let Effect::Render(request) = self { Some(request) } else { None }
        }
    }
    ::crux_core::__crux_core_testing_items! {
        impl Effect { #[doc(hidden)] #[track_caller] pub fn expect_render(self) ->
        ::crux_core::Request < RenderOperation > { match self { Effect::Render(request) =>
        request, effect => { let actual = match & effect { Effect::Render(_) => "Render",
        Effect::Http(_) => "Http", }; panic!("expected {} effect, got {actual}", "Render") }
        } } }
    }
    impl Effect {
        pub fn is_http(&self) -> bool {
            if let Effect::Http(_) = self { true } else { false }
        }
        pub fn into_http(self) -> Option<::crux_core::Request<HttpRequest>> {
            if let Effect::Http(request) = self { Some(request) } else { None }
        }
    }
    ::crux_core::__crux_core_testing_items! {
        impl Effect { #[doc(hidden)] #[track_caller] pub fn expect_http(self) ->
        ::crux_core::Request < HttpRequest > { match self { Effect::Http(request) => request,
        effect => { let actual = match & effect { Effect::Render(_) => "Render",
        Effect::Http(_) => "Http", }; panic!("expected {} effect, got {actual}", "Http") } }
        } }
    }
    ::crux_core::__crux_core_testing_items! {
        #[doc(hidden)] pub trait EffectTestExt < Event > where Event : ::core::marker::Send +
        'static, { fn expect_render(& mut self) -> & mut Self; fn expect_render_with < F > (&
        mut self, f : F) -> & mut Self where F : ::core::ops::FnOnce(& RenderOperation); fn
        expect_only_render(& mut self); fn expect_only_render_with < F > (& mut self, f : F)
        where F : ::core::ops::FnOnce(& RenderOperation); fn resolve_render < F > (& mut
        self, f : F) -> & mut Self where F : ::core::ops::FnOnce(& RenderOperation) -> <
        RenderOperation as ::crux_core::capability::Operation > ::Output; fn expect_http(&
        mut self) -> & mut Self; fn expect_http_with < F > (& mut self, f : F) -> & mut Self
        where F : ::core::ops::FnOnce(& HttpRequest); fn expect_only_http(& mut self); fn
        expect_only_http_with < F > (& mut self, f : F) where F : ::core::ops::FnOnce(&
        HttpRequest); fn resolve_http < F > (& mut self, f : F) -> & mut Self where F :
        ::core::ops::FnOnce(& HttpRequest) -> < HttpRequest as
        ::crux_core::capability::Operation > ::Output; fn then_event < F > (& mut self, f :
        F) -> & mut Self where F : ::core::ops::FnOnce(& Event); } #[doc(hidden)] impl <
        Event > EffectTestExt < Event > for ::crux_core::Command < Effect, Event > where
        Event : ::core::marker::Send + 'static, { #[track_caller] fn expect_render(& mut
        self) -> & mut Self { let effect = self.effects().next().unwrap_or_else(||
        panic!("expected Render effect but no more effects remain")); let _ = effect
        .expect_render(); self } #[track_caller] fn expect_render_with < F > (& mut self, f :
        F) -> & mut Self where F : ::core::ops::FnOnce(& RenderOperation), { let effect =
        self.effects().next().unwrap_or_else(||
        panic!("expected Render effect but no more effects remain")); let req = effect
        .expect_render(); f(& req.operation); self } #[track_caller] fn expect_only_render(&
        mut self) { let effect = self.effects().next().unwrap_or_else(||
        panic!("expected Render effect but no more effects remain")); let _ = effect
        .expect_render(); let remaining_effects = self.effects().count(); let
        remaining_events = self.events().count(); assert!(remaining_effects +
        remaining_events == 0,
        "expected command to be done, found {remaining_effects} effects and {remaining_events} events",);
        } #[track_caller] fn expect_only_render_with < F > (& mut self, f : F) where F :
        ::core::ops::FnOnce(& RenderOperation), { let effect = self.effects().next()
        .unwrap_or_else(|| panic!("expected Render effect but no more effects remain")); let
        req = effect.expect_render(); f(& req.operation); let remaining_effects = self
        .effects().count(); let remaining_events = self.events().count();
        assert!(remaining_effects + remaining_events == 0,
        "expected command to be done, found {remaining_effects} effects and {remaining_events} events",);
        } #[track_caller] fn resolve_render < F > (& mut self, f : F) -> & mut Self where F :
        ::core::ops::FnOnce(& RenderOperation) -> < RenderOperation as
        ::crux_core::capability::Operation > ::Output, { let effect = self.effects().next()
        .unwrap_or_else(|| panic!("expected Render effect but no more effects remain")); let
        mut req = effect.expect_render(); let output = f(& req.operation); req
        .resolve(output).expect("resolve failed"); self } #[track_caller] fn expect_http(&
        mut self) -> & mut Self { let effect = self.effects().next().unwrap_or_else(||
        panic!("expected Http effect but no more effects remain")); let _ = effect
        .expect_http(); self } #[track_caller] fn expect_http_with < F > (& mut self, f : F)
        -> & mut Self where F : ::core::ops::FnOnce(& HttpRequest), { let effect = self
        .effects().next().unwrap_or_else(||
        panic!("expected Http effect but no more effects remain")); let req = effect
        .expect_http(); f(& req.operation); self } #[track_caller] fn expect_only_http(& mut
        self) { let effect = self.effects().next().unwrap_or_else(||
        panic!("expected Http effect but no more effects remain")); let _ = effect
        .expect_http(); let remaining_effects = self.effects().count(); let remaining_events
        = self.events().count(); assert!(remaining_effects + remaining_events == 0,
        "expected command to be done, found {remaining_effects} effects and {remaining_events} events",);
        } #[track_caller] fn expect_only_http_with < F > (& mut self, f : F) where F :
        ::core::ops::FnOnce(& HttpRequest), { let effect = self.effects().next()
        .unwrap_or_else(|| panic!("expected Http effect but no more effects remain")); let
        req = effect.expect_http(); f(& req.operation); let remaining_effects = self
        .effects().count(); let remaining_events = self.events().count();
        assert!(remaining_effects + remaining_events == 0,
        "expected command to be done, found {remaining_effects} effects and {remaining_events} events",);
        } #[track_caller] fn resolve_http < F > (& mut self, f : F) -> & mut Self where F :
        ::core::ops::FnOnce(& HttpRequest) -> < HttpRequest as
        ::crux_core::capability::Operation > ::Output, { let effect = self.effects().next()
        .unwrap_or_else(|| panic!("expected Http effect but no more effects remain")); let
        mut req = effect.expect_http(); let output = f(& req.operation); req.resolve(output)
        .expect("resolve failed"); self } #[track_caller] fn then_event < F > (& mut self, f
        : F) -> & mut Self where F : ::core::ops::FnOnce(& Event), { let ev = self.events()
        .next().unwrap_or_else(|| panic!("expected an event but got none")); f(& ev); self }
        }
    }
    #[cfg(feature = "facet_typegen")]
    impl ::crux_core::type_generation::facet::Export for Effect {
        fn register_types(
            generator: &mut ::crux_core::type_generation::facet::TypeRegistry,
        ) -> Result<
            &mut ::crux_core::type_generation::facet::TypeRegistry,
            ::crux_core::type_generation::facet::TypeGenError,
        > {
            use ::crux_core::capability::Operation;
            let generator = generator
                .register_in_namespace_of::<
                    EffectFfi,
                >(|generator| {
                    let generator = <RenderOperation>::register_types_facet(generator)
                        .map_err(|err| ::crux_core::type_generation::facet::TypeGenError::Generation(
                            err.to_string(),
                        ))?;
                    let generator = <HttpRequest>::register_types_facet(generator)
                        .map_err(|err| ::crux_core::type_generation::facet::TypeGenError::Generation(
                            err.to_string(),
                        ))?;
                    Ok(generator)
                })?;
            generator
                .register_type::<EffectFfi>()
                .map_err(|err| ::crux_core::type_generation::facet::TypeGenError::Generation(
                    err.to_string(),
                ))?
                .register_type::<::crux_core::bridge::Request<EffectFfi>>()
                .map_err(|err| ::crux_core::type_generation::facet::TypeGenError::Generation(
                    err.to_string(),
                ))?
                .register_type::<::crux_core::bridge::Requests<EffectFfi>>()
                .map_err(|err| ::crux_core::type_generation::facet::TypeGenError::Generation(
                    err.to_string(),
                ))?;
            generator
                .register_effect::<EffectFfi>()?
                .variant::<RenderOperation>("Render")?
                .variant::<HttpRequest>("Http")?
                .finish();
            Ok(generator)
        }
    }
    "#);
}

#[test]
fn multiple_without_typegen() {
    let input = parse_quote! {
        pub enum Effect {
            Render(RenderOperation),
            Http(HttpRequest),
        }
    };

    let actual = effect_impl(None, input);

    insta::assert_snapshot!(pretty_print(&actual), @r#"
    pub enum Effect {
        Render(::crux_core::Request<RenderOperation>),
        Http(::crux_core::Request<HttpRequest>),
    }
    impl crux_core::Effect for Effect {}
    impl From<::crux_core::Request<RenderOperation>> for Effect {
        fn from(value: ::crux_core::Request<RenderOperation>) -> Self {
            Self::Render(value)
        }
    }
    impl TryFrom<Effect> for ::crux_core::Request<RenderOperation> {
        type Error = Effect;
        fn try_from(value: Effect) -> Result<Self, Self::Error> {
            if let Effect::Render(value) = value { Ok(value) } else { Err(value) }
        }
    }
    impl From<::crux_core::Request<HttpRequest>> for Effect {
        fn from(value: ::crux_core::Request<HttpRequest>) -> Self {
            Self::Http(value)
        }
    }
    impl TryFrom<Effect> for ::crux_core::Request<HttpRequest> {
        type Error = Effect;
        fn try_from(value: Effect) -> Result<Self, Self::Error> {
            if let Effect::Http(value) = value { Ok(value) } else { Err(value) }
        }
    }
    impl Effect {
        pub fn is_render(&self) -> bool {
            if let Effect::Render(_) = self { true } else { false }
        }
        pub fn into_render(self) -> Option<::crux_core::Request<RenderOperation>> {
            if let Effect::Render(request) = self { Some(request) } else { None }
        }
    }
    ::crux_core::__crux_core_testing_items! {
        impl Effect { #[doc(hidden)] #[track_caller] pub fn expect_render(self) ->
        ::crux_core::Request < RenderOperation > { match self { Effect::Render(request) =>
        request, effect => { let actual = match & effect { Effect::Render(_) => "Render",
        Effect::Http(_) => "Http", }; panic!("expected {} effect, got {actual}", "Render") }
        } } }
    }
    impl Effect {
        pub fn is_http(&self) -> bool {
            if let Effect::Http(_) = self { true } else { false }
        }
        pub fn into_http(self) -> Option<::crux_core::Request<HttpRequest>> {
            if let Effect::Http(request) = self { Some(request) } else { None }
        }
    }
    ::crux_core::__crux_core_testing_items! {
        impl Effect { #[doc(hidden)] #[track_caller] pub fn expect_http(self) ->
        ::crux_core::Request < HttpRequest > { match self { Effect::Http(request) => request,
        effect => { let actual = match & effect { Effect::Render(_) => "Render",
        Effect::Http(_) => "Http", }; panic!("expected {} effect, got {actual}", "Http") } }
        } }
    }
    ::crux_core::__crux_core_testing_items! {
        #[doc(hidden)] pub trait EffectTestExt < Event > where Event : ::core::marker::Send +
        'static, { fn expect_render(& mut self) -> & mut Self; fn expect_render_with < F > (&
        mut self, f : F) -> & mut Self where F : ::core::ops::FnOnce(& RenderOperation); fn
        expect_only_render(& mut self); fn expect_only_render_with < F > (& mut self, f : F)
        where F : ::core::ops::FnOnce(& RenderOperation); fn resolve_render < F > (& mut
        self, f : F) -> & mut Self where F : ::core::ops::FnOnce(& RenderOperation) -> <
        RenderOperation as ::crux_core::capability::Operation > ::Output; fn expect_http(&
        mut self) -> & mut Self; fn expect_http_with < F > (& mut self, f : F) -> & mut Self
        where F : ::core::ops::FnOnce(& HttpRequest); fn expect_only_http(& mut self); fn
        expect_only_http_with < F > (& mut self, f : F) where F : ::core::ops::FnOnce(&
        HttpRequest); fn resolve_http < F > (& mut self, f : F) -> & mut Self where F :
        ::core::ops::FnOnce(& HttpRequest) -> < HttpRequest as
        ::crux_core::capability::Operation > ::Output; fn then_event < F > (& mut self, f :
        F) -> & mut Self where F : ::core::ops::FnOnce(& Event); } #[doc(hidden)] impl <
        Event > EffectTestExt < Event > for ::crux_core::Command < Effect, Event > where
        Event : ::core::marker::Send + 'static, { #[track_caller] fn expect_render(& mut
        self) -> & mut Self { let effect = self.effects().next().unwrap_or_else(||
        panic!("expected Render effect but no more effects remain")); let _ = effect
        .expect_render(); self } #[track_caller] fn expect_render_with < F > (& mut self, f :
        F) -> & mut Self where F : ::core::ops::FnOnce(& RenderOperation), { let effect =
        self.effects().next().unwrap_or_else(||
        panic!("expected Render effect but no more effects remain")); let req = effect
        .expect_render(); f(& req.operation); self } #[track_caller] fn expect_only_render(&
        mut self) { let effect = self.effects().next().unwrap_or_else(||
        panic!("expected Render effect but no more effects remain")); let _ = effect
        .expect_render(); let remaining_effects = self.effects().count(); let
        remaining_events = self.events().count(); assert!(remaining_effects +
        remaining_events == 0,
        "expected command to be done, found {remaining_effects} effects and {remaining_events} events",);
        } #[track_caller] fn expect_only_render_with < F > (& mut self, f : F) where F :
        ::core::ops::FnOnce(& RenderOperation), { let effect = self.effects().next()
        .unwrap_or_else(|| panic!("expected Render effect but no more effects remain")); let
        req = effect.expect_render(); f(& req.operation); let remaining_effects = self
        .effects().count(); let remaining_events = self.events().count();
        assert!(remaining_effects + remaining_events == 0,
        "expected command to be done, found {remaining_effects} effects and {remaining_events} events",);
        } #[track_caller] fn resolve_render < F > (& mut self, f : F) -> & mut Self where F :
        ::core::ops::FnOnce(& RenderOperation) -> < RenderOperation as
        ::crux_core::capability::Operation > ::Output, { let effect = self.effects().next()
        .unwrap_or_else(|| panic!("expected Render effect but no more effects remain")); let
        mut req = effect.expect_render(); let output = f(& req.operation); req
        .resolve(output).expect("resolve failed"); self } #[track_caller] fn expect_http(&
        mut self) -> & mut Self { let effect = self.effects().next().unwrap_or_else(||
        panic!("expected Http effect but no more effects remain")); let _ = effect
        .expect_http(); self } #[track_caller] fn expect_http_with < F > (& mut self, f : F)
        -> & mut Self where F : ::core::ops::FnOnce(& HttpRequest), { let effect = self
        .effects().next().unwrap_or_else(||
        panic!("expected Http effect but no more effects remain")); let req = effect
        .expect_http(); f(& req.operation); self } #[track_caller] fn expect_only_http(& mut
        self) { let effect = self.effects().next().unwrap_or_else(||
        panic!("expected Http effect but no more effects remain")); let _ = effect
        .expect_http(); let remaining_effects = self.effects().count(); let remaining_events
        = self.events().count(); assert!(remaining_effects + remaining_events == 0,
        "expected command to be done, found {remaining_effects} effects and {remaining_events} events",);
        } #[track_caller] fn expect_only_http_with < F > (& mut self, f : F) where F :
        ::core::ops::FnOnce(& HttpRequest), { let effect = self.effects().next()
        .unwrap_or_else(|| panic!("expected Http effect but no more effects remain")); let
        req = effect.expect_http(); f(& req.operation); let remaining_effects = self
        .effects().count(); let remaining_events = self.events().count();
        assert!(remaining_effects + remaining_events == 0,
        "expected command to be done, found {remaining_effects} effects and {remaining_events} events",);
        } #[track_caller] fn resolve_http < F > (& mut self, f : F) -> & mut Self where F :
        ::core::ops::FnOnce(& HttpRequest) -> < HttpRequest as
        ::crux_core::capability::Operation > ::Output, { let effect = self.effects().next()
        .unwrap_or_else(|| panic!("expected Http effect but no more effects remain")); let
        mut req = effect.expect_http(); let output = f(& req.operation); req.resolve(output)
        .expect("resolve failed"); self } #[track_caller] fn then_event < F > (& mut self, f
        : F) -> & mut Self where F : ::core::ops::FnOnce(& Event), { let ev = self.events()
        .next().unwrap_or_else(|| panic!("expected an event but got none")); f(& ev); self }
        }
    }
    "#);
}

#[test]
fn single_without_typegen_with_attributes() {
    let input = parse_quote! {
        #[derive(Debug, PartialEq)]
        pub enum Effect {
            Render(RenderOperation),
        }
    };

    let actual = effect_impl(None, input);

    insta::assert_snapshot!(pretty_print(&actual), @r#"
    #[derive(Debug, PartialEq)]
    pub enum Effect {
        Render(::crux_core::Request<RenderOperation>),
    }
    impl crux_core::Effect for Effect {}
    impl From<::crux_core::Request<RenderOperation>> for Effect {
        fn from(value: ::crux_core::Request<RenderOperation>) -> Self {
            Self::Render(value)
        }
    }
    impl TryFrom<Effect> for ::crux_core::Request<RenderOperation> {
        type Error = Effect;
        fn try_from(value: Effect) -> Result<Self, Self::Error> {
            if let Effect::Render(value) = value { Ok(value) } else { Err(value) }
        }
    }
    impl Effect {
        pub fn is_render(&self) -> bool {
            if let Effect::Render(_) = self { true } else { false }
        }
        pub fn into_render(self) -> Option<::crux_core::Request<RenderOperation>> {
            if let Effect::Render(request) = self { Some(request) } else { None }
        }
    }
    ::crux_core::__crux_core_testing_items! {
        impl Effect { #[doc(hidden)] #[track_caller] pub fn expect_render(self) ->
        ::crux_core::Request < RenderOperation > { match self { Effect::Render(request) =>
        request, effect => { let actual = match & effect { Effect::Render(_) => "Render", };
        panic!("expected {} effect, got {actual}", "Render") } } } }
    }
    ::crux_core::__crux_core_testing_items! {
        #[doc(hidden)] pub trait EffectTestExt < Event > where Event : ::core::marker::Send +
        'static, { fn expect_render(& mut self) -> & mut Self; fn expect_render_with < F > (&
        mut self, f : F) -> & mut Self where F : ::core::ops::FnOnce(& RenderOperation); fn
        expect_only_render(& mut self); fn expect_only_render_with < F > (& mut self, f : F)
        where F : ::core::ops::FnOnce(& RenderOperation); fn resolve_render < F > (& mut
        self, f : F) -> & mut Self where F : ::core::ops::FnOnce(& RenderOperation) -> <
        RenderOperation as ::crux_core::capability::Operation > ::Output; fn then_event < F >
        (& mut self, f : F) -> & mut Self where F : ::core::ops::FnOnce(& Event); }
        #[doc(hidden)] impl < Event > EffectTestExt < Event > for ::crux_core::Command <
        Effect, Event > where Event : ::core::marker::Send + 'static, { #[track_caller] fn
        expect_render(& mut self) -> & mut Self { let effect = self.effects().next()
        .unwrap_or_else(|| panic!("expected Render effect but no more effects remain")); let
        _ = effect.expect_render(); self } #[track_caller] fn expect_render_with < F > (& mut
        self, f : F) -> & mut Self where F : ::core::ops::FnOnce(& RenderOperation), { let
        effect = self.effects().next().unwrap_or_else(||
        panic!("expected Render effect but no more effects remain")); let req = effect
        .expect_render(); f(& req.operation); self } #[track_caller] fn expect_only_render(&
        mut self) { let effect = self.effects().next().unwrap_or_else(||
        panic!("expected Render effect but no more effects remain")); let _ = effect
        .expect_render(); let remaining_effects = self.effects().count(); let
        remaining_events = self.events().count(); assert!(remaining_effects +
        remaining_events == 0,
        "expected command to be done, found {remaining_effects} effects and {remaining_events} events",);
        } #[track_caller] fn expect_only_render_with < F > (& mut self, f : F) where F :
        ::core::ops::FnOnce(& RenderOperation), { let effect = self.effects().next()
        .unwrap_or_else(|| panic!("expected Render effect but no more effects remain")); let
        req = effect.expect_render(); f(& req.operation); let remaining_effects = self
        .effects().count(); let remaining_events = self.events().count();
        assert!(remaining_effects + remaining_events == 0,
        "expected command to be done, found {remaining_effects} effects and {remaining_events} events",);
        } #[track_caller] fn resolve_render < F > (& mut self, f : F) -> & mut Self where F :
        ::core::ops::FnOnce(& RenderOperation) -> < RenderOperation as
        ::crux_core::capability::Operation > ::Output, { let effect = self.effects().next()
        .unwrap_or_else(|| panic!("expected Render effect but no more effects remain")); let
        mut req = effect.expect_render(); let output = f(& req.operation); req
        .resolve(output).expect("resolve failed"); self } #[track_caller] fn then_event < F >
        (& mut self, f : F) -> & mut Self where F : ::core::ops::FnOnce(& Event), { let ev =
        self.events().next().unwrap_or_else(|| panic!("expected an event but got none")); f(&
        ev); self } }
    }
    "#);
}

#[test]
fn facet_typegen_with_namespace_attribute() {
    let args = Some(format_ident!("facet_typegen"));
    let input = parse_quote! {
        #[facet(facet_generate_attrs::namespace = "crux")]
        pub enum Effect {
            Render(RenderOperation),
        }
    };

    let actual = effect_impl(args, input);

    insta::assert_snapshot!(pretty_print(&actual), @r#"
    pub enum Effect {
        Render(::crux_core::Request<RenderOperation>),
    }
    #[derive(::serde::Serialize, ::serde::Deserialize)]
    #[serde(rename = "Effect")]
    #[cfg_attr(
        feature = "facet_typegen",
        derive(::facet::Facet),
        facet(facet_generate_attrs::namespace = "crux"),
        facet(rename = "Effect"),
        repr(C)
    )]
    pub enum EffectFfi {
        Render(RenderOperation),
    }
    impl crux_core::Effect for Effect {}
    impl crux_core::EffectFFI for Effect {
        type Ffi = EffectFfi;
        const VARIANT_COUNT: u16 = 1u16;
        fn variant_index(&self) -> u8 {
            match self {
                Effect::Render(_) => 0u8,
            }
        }
        fn variant_name(index: u8) -> Option<&'static str> {
            match index {
                0u8 => Some("Render"),
                _ => None,
            }
        }
        fn serialize<T: ::crux_core::bridge::FfiFormat>(
            self,
        ) -> (Self::Ffi, ::crux_core::bridge::ResolveSerialized<T>) {
            match self {
                Effect::Render(request) => request.serialize(EffectFfi::Render),
            }
        }
    }
    impl From<::crux_core::Request<RenderOperation>> for Effect {
        fn from(value: ::crux_core::Request<RenderOperation>) -> Self {
            Self::Render(value)
        }
    }
    impl TryFrom<Effect> for ::crux_core::Request<RenderOperation> {
        type Error = Effect;
        fn try_from(value: Effect) -> Result<Self, Self::Error> {
            if let Effect::Render(value) = value { Ok(value) } else { Err(value) }
        }
    }
    impl Effect {
        pub fn is_render(&self) -> bool {
            if let Effect::Render(_) = self { true } else { false }
        }
        pub fn into_render(self) -> Option<::crux_core::Request<RenderOperation>> {
            if let Effect::Render(request) = self { Some(request) } else { None }
        }
    }
    ::crux_core::__crux_core_testing_items! {
        impl Effect { #[doc(hidden)] #[track_caller] pub fn expect_render(self) ->
        ::crux_core::Request < RenderOperation > { match self { Effect::Render(request) =>
        request, effect => { let actual = match & effect { Effect::Render(_) => "Render", };
        panic!("expected {} effect, got {actual}", "Render") } } } }
    }
    ::crux_core::__crux_core_testing_items! {
        #[doc(hidden)] pub trait EffectTestExt < Event > where Event : ::core::marker::Send +
        'static, { fn expect_render(& mut self) -> & mut Self; fn expect_render_with < F > (&
        mut self, f : F) -> & mut Self where F : ::core::ops::FnOnce(& RenderOperation); fn
        expect_only_render(& mut self); fn expect_only_render_with < F > (& mut self, f : F)
        where F : ::core::ops::FnOnce(& RenderOperation); fn resolve_render < F > (& mut
        self, f : F) -> & mut Self where F : ::core::ops::FnOnce(& RenderOperation) -> <
        RenderOperation as ::crux_core::capability::Operation > ::Output; fn then_event < F >
        (& mut self, f : F) -> & mut Self where F : ::core::ops::FnOnce(& Event); }
        #[doc(hidden)] impl < Event > EffectTestExt < Event > for ::crux_core::Command <
        Effect, Event > where Event : ::core::marker::Send + 'static, { #[track_caller] fn
        expect_render(& mut self) -> & mut Self { let effect = self.effects().next()
        .unwrap_or_else(|| panic!("expected Render effect but no more effects remain")); let
        _ = effect.expect_render(); self } #[track_caller] fn expect_render_with < F > (& mut
        self, f : F) -> & mut Self where F : ::core::ops::FnOnce(& RenderOperation), { let
        effect = self.effects().next().unwrap_or_else(||
        panic!("expected Render effect but no more effects remain")); let req = effect
        .expect_render(); f(& req.operation); self } #[track_caller] fn expect_only_render(&
        mut self) { let effect = self.effects().next().unwrap_or_else(||
        panic!("expected Render effect but no more effects remain")); let _ = effect
        .expect_render(); let remaining_effects = self.effects().count(); let
        remaining_events = self.events().count(); assert!(remaining_effects +
        remaining_events == 0,
        "expected command to be done, found {remaining_effects} effects and {remaining_events} events",);
        } #[track_caller] fn expect_only_render_with < F > (& mut self, f : F) where F :
        ::core::ops::FnOnce(& RenderOperation), { let effect = self.effects().next()
        .unwrap_or_else(|| panic!("expected Render effect but no more effects remain")); let
        req = effect.expect_render(); f(& req.operation); let remaining_effects = self
        .effects().count(); let remaining_events = self.events().count();
        assert!(remaining_effects + remaining_events == 0,
        "expected command to be done, found {remaining_effects} effects and {remaining_events} events",);
        } #[track_caller] fn resolve_render < F > (& mut self, f : F) -> & mut Self where F :
        ::core::ops::FnOnce(& RenderOperation) -> < RenderOperation as
        ::crux_core::capability::Operation > ::Output, { let effect = self.effects().next()
        .unwrap_or_else(|| panic!("expected Render effect but no more effects remain")); let
        mut req = effect.expect_render(); let output = f(& req.operation); req
        .resolve(output).expect("resolve failed"); self } #[track_caller] fn then_event < F >
        (& mut self, f : F) -> & mut Self where F : ::core::ops::FnOnce(& Event), { let ev =
        self.events().next().unwrap_or_else(|| panic!("expected an event but got none")); f(&
        ev); self } }
    }
    #[cfg(feature = "facet_typegen")]
    impl ::crux_core::type_generation::facet::Export for Effect {
        fn register_types(
            generator: &mut ::crux_core::type_generation::facet::TypeRegistry,
        ) -> Result<
            &mut ::crux_core::type_generation::facet::TypeRegistry,
            ::crux_core::type_generation::facet::TypeGenError,
        > {
            use ::crux_core::capability::Operation;
            let generator = generator
                .register_in_namespace_of::<
                    EffectFfi,
                >(|generator| {
                    let generator = <RenderOperation>::register_types_facet(generator)
                        .map_err(|err| ::crux_core::type_generation::facet::TypeGenError::Generation(
                            err.to_string(),
                        ))?;
                    Ok(generator)
                })?;
            generator
                .register_type::<EffectFfi>()
                .map_err(|err| ::crux_core::type_generation::facet::TypeGenError::Generation(
                    err.to_string(),
                ))?
                .register_type::<::crux_core::bridge::Request<EffectFfi>>()
                .map_err(|err| ::crux_core::type_generation::facet::TypeGenError::Generation(
                    err.to_string(),
                ))?
                .register_type::<::crux_core::bridge::Requests<EffectFfi>>()
                .map_err(|err| ::crux_core::type_generation::facet::TypeGenError::Generation(
                    err.to_string(),
                ))?;
            generator
                .register_effect::<EffectFfi>()?
                .variant::<RenderOperation>("Render")?
                .finish();
            Ok(generator)
        }
    }
    "#);
}

/// A generic operation type has to be registered through a *qualified* path.
///
/// `#operation` is a `syn::Type`, and every other use of it in the expansion is
/// in type position, where a generic argument list is unambiguous. These two are
/// in expression position, where `Navigate<Route>::register_types(generator)`
/// parses as a chain of comparisons instead — the generated code does not
/// compile, and the error surfaces inside macro output rather than at the
/// definition. `<Navigate<Route>>::register_types(generator)` parses for any
/// type, generic or not.
///
/// `pretty_print` parses the expansion, so this test panics rather than fails
/// when the qualification is missing.
#[test]
fn a_generic_operation_registers_through_a_qualified_path() {
    let args = Some(format_ident!("facet_typegen"));
    let input = parse_quote! {
        pub enum Effect {
            Navigate(Navigate<Route>),
        }
    };

    let expanded = pretty_print(&effect_impl(args, input));

    assert!(
        expanded.contains("<Navigate<Route>>::register_types_facet"),
        "a generic operation should register through a qualified path:\n{expanded}"
    );
}

/// Expand `input` with `facet_typegen` and pretty-print the result.
fn expand_facet(input: syn::ItemEnum) -> String {
    pretty_print(&effect_impl(Some(format_ident!("facet_typegen")), input))
}

#[test]
fn a_group_is_recorded_and_removed_from_the_emitted_enums() {
    let actual = expand_facet(parse_quote! {
        pub enum Effect {
            Render(RenderOperation),
            #[codegen(group = "Store")]
            Get(Get),
            /// The doc stays on the FFI copy.
            #[codegen(group = "Store")]
            Set(Set),
            Locate(Locate),
        }
    });

    // The builder chain is split over lines, so compare without whitespace.
    let chain: String = actual.split_whitespace().collect();
    assert!(chain.contains(r#".variant::<Get>("Get")?.group("Store").variant::<Set>("Set")?.group("Store").variant::<Locate>("Locate")?.finish()"#), "{actual}");
    assert!(!actual.contains("codegen"), "{actual}");
    assert!(actual.contains("/// The doc stays on the FFI copy."));
    assert!(!actual.contains("compile_error"));
}

/// Only type generation reads a group, so without `facet_typegen` the
/// attribute is an error. The macro still removes it from the emitted enum, so
/// that rustc does not also report an unknown attribute.
#[test]
fn a_group_needs_facet_typegen() {
    let input: syn::ItemEnum = parse_quote! {
        pub enum Effect {
            #[codegen(group = "Store")]
            Get(Get),
        }
    };
    let errors = compile_errors_with(None, input.clone());

    assert_eq!(
        errors,
        ["`#[codegen(group = ...)]` needs `#[effect(facet_typegen)]`"]
    );

    let actual = pretty_print(&effect_impl(None, input));
    assert!(!actual.contains(r#"codegen(group = "Store")"#), "{actual}");
}

/// Expand `input` with `facet_typegen` and return the messages of the compile
/// errors it emits.
fn compile_errors(input: syn::ItemEnum) -> Vec<String> {
    compile_errors_with(Some(format_ident!("facet_typegen")), input)
}

/// Expand `input` with the macro arguments `args` and return the messages of
/// the compile errors it emits.
fn compile_errors_with(args: Option<syn::Ident>, input: syn::ItemEnum) -> Vec<String> {
    let output = effect_impl(args, input);
    let file: syn::File = syn::parse2(output).expect("the expansion should parse");
    file.items
        .iter()
        .filter_map(|item| match item {
            syn::Item::Macro(item)
                if item.mac.path.segments.last().unwrap().ident == "compile_error" =>
            {
                let message: syn::LitStr = item.mac.parse_body().expect("a string message");
                Some(message.value())
            }
            _ => None,
        })
        .collect()
}

#[test]
fn a_group_must_be_upper_camel_case() {
    for name in ["store", "HTTP", "Key_Value", "", "Store Front"] {
        let group = syn::LitStr::new(name, proc_macro2::Span::call_site());
        let errors = compile_errors(parse_quote! {
            pub enum Effect {
                #[codegen(group = #group)]
                Get(Get),
            }
        });

        assert_eq!(errors.len(), 1, "{name}: {errors:?}");
        assert!(
            errors[0].contains(&format!(
                "the group name `{name}` is not in upper camel case"
            )),
            "{name}: {errors:?}"
        );
    }
}

/// The error suggests the upper camel case spelling of the name.
#[test]
fn a_group_error_suggests_a_name() {
    for (name, suggestion) in [("HTTP", "Http"), ("key_value", "KeyValue"), ("", "Store")] {
        let group = syn::LitStr::new(name, proc_macro2::Span::call_site());
        let errors = compile_errors(parse_quote! {
            pub enum Effect {
                #[codegen(group = #group)]
                Get(Get),
            }
        });

        assert!(
            errors[0].ends_with(&format!("use a name such as \"{suggestion}\"")),
            "{name}: {errors:?}"
        );
    }
}

#[test]
fn a_variant_is_in_one_group_only() {
    let errors = compile_errors(parse_quote! {
        pub enum Effect {
            #[codegen(group = "Store")]
            #[codegen(group = "Network")]
            Get(Get),
        }
    });

    assert_eq!(errors, ["a variant can be in only one group"]);
}

#[test]
fn an_unknown_codegen_key_is_rejected() {
    let errors = compile_errors(parse_quote! {
        pub enum Effect {
            #[codegen(grup = "Store")]
            Get(Get),
        }
    });

    assert_eq!(
        errors,
        ["unknown key `grup` in `#[codegen(...)]`, expected `group = \"Name\"`"]
    );
}

#[test]
fn an_empty_codegen_is_rejected() {
    let errors = compile_errors(parse_quote! {
        pub enum Effect {
            #[codegen()]
            Get(Get),
        }
    });

    assert_eq!(
        errors,
        ["`#[codegen()]` is empty, expected `#[codegen(group = \"Name\")]`"]
    );
}

#[test]
fn codegen_on_the_enum_is_rejected() {
    let input = parse_quote! {
        #[codegen(group = "Store")]
        pub enum Effect {
            Get(Get),
        }
    };
    let errors = compile_errors(input);

    assert_eq!(
        errors,
        ["`#[codegen(...)]` goes on a variant of the effect enum, not on the enum"]
    );
}

/// An error still leaves the enum in place, so that rustc reports only the
/// error, not every use of the enum as well.
#[test]
fn an_error_still_emits_the_enum() {
    let actual = expand_facet(parse_quote! {
        pub enum Effect {
            #[codegen(group = "store")]
            Get(Get),
        }
    });

    assert!(actual.contains("compile_error"));
    assert!(actual.contains("pub enum Effect {"));
    assert!(actual.contains("impl crux_core::EffectFFI for Effect"));
}
