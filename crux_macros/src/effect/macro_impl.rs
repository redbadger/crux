use heck::ToSnakeCase;
use proc_macro2::{Span, TokenStream};
use quote::{ToTokens, format_ident, quote};
use syn::{Ident, ItemEnum, Type};

#[derive(Clone)]
struct Effect {
    ident: Ident,
    /// The operation type, or for a nested variant, the child effect type.
    operation: Type,
    /// SPIKE: nested effects. The variant is marked `#[effect(nested)]` and holds
    /// a child effect enum, not a `Request<Op>`.
    nested: bool,
}

/// Whether `attr` is `#[effect(nested)]`.
fn is_nested_attr(attr: &syn::Attribute) -> bool {
    attr.path().is_ident("effect")
        && attr
            .parse_args::<Ident>()
            .is_ok_and(|arg| arg == format_ident!("nested"))
}

/// The request id carries the effect's variant index in 8 bits.
pub const MAX_VARIANTS: usize = 256;

enum TypegenKind {
    Facet,
    None,
}

#[allow(clippy::fallible_impl_from)]
impl From<Option<Ident>> for TypegenKind {
    fn from(value: Option<Ident>) -> Self {
        match value {
            Some(x) if x == format_ident!("facet_typegen") => Self::Facet,
            Some(x) if x == format_ident!("typegen") => panic!(
                "`#[effect(typegen)]` (serde type generation) was removed in crux_core 0.21; use `#[effect(facet_typegen)]`"
            ),
            Some(x) => panic!("Unexpected attribute: {x}, did you mean facet_typegen?"),
            None => Self::None,
        }
    }
}

#[allow(clippy::too_many_lines)]
pub fn effect_impl(args: Option<Ident>, input: ItemEnum) -> TokenStream {
    let attrs = &input.attrs;
    let enum_ident = &input.ident;
    let typegen_kind: TypegenKind = args.into();
    let enum_ident_str = enum_ident.to_string();

    // Separate facet attributes from other attributes
    let (facet_attrs, non_facet_attrs): (Vec<_>, Vec<_>) =
        attrs.iter().partition(|attr| attr.path().is_ident("facet"));

    let mut ffi_enum = input.clone();
    ffi_enum.ident = format_ident!("{}Ffi", enum_ident);
    ffi_enum.attrs = vec![];
    // SPIKE: nested effects. A nested variant carries the child's FFI enum.
    for variant in &mut ffi_enum.variants {
        let nested = variant.attrs.iter().any(is_nested_attr);
        variant.attrs.retain(|attr| !is_nested_attr(attr));
        if nested && let Some(field) = variant.fields.iter_mut().next() {
            let child = field.ty.clone();
            field.ty = syn::parse_quote!(<#child as ::crux_core::EffectFFI>::Ffi);
        }
    }
    let ffi_enum_ident = &ffi_enum.ident;

    let ffi_enum = match typegen_kind {
        TypegenKind::Facet => {
            let facet_meta_attrs = facet_attrs.iter().map(|attr| &attr.meta);

            quote! {
                #[derive(::serde::Serialize, ::serde::Deserialize)]
                #[serde(rename = #enum_ident_str)]
                #[cfg_attr(
                    feature = "facet_typegen",
                    derive(::facet::Facet),
                    #(#facet_meta_attrs,)*
                    facet(rename = #enum_ident_str),
                    repr(C)
                )]
                #ffi_enum
            }
        }
        TypegenKind::None => quote! {},
    };

    // The bridge packs the variant index into 8 bits of the request id, so an
    // effect enum can have at most 256 variants.
    assert!(
        input.variants.len() <= MAX_VARIANTS,
        "an effect enum can have at most {MAX_VARIANTS} variants, because the bridge packs the \
         variant index into 8 bits of the request id, but `{enum_ident}` has {}",
        input.variants.len()
    );

    let variant_count = u16::try_from(input.variants.len()).expect("variant count checked above");

    let effects = input.variants.into_iter().map(|variant| {
        let ident = variant.ident;
        let nested = variant.attrs.iter().any(is_nested_attr);
        let operation = variant
            .fields
            .into_iter()
            .next()
            .expect("each variant is expected to be a tuple with one field")
            .ty;
        Effect {
            ident,
            operation,
            nested,
        }
    });
    let effects = effects.collect::<Vec<_>>();
    let has_nested = effects.iter().any(|effect| effect.nested);
    let own_effects = effects
        .iter()
        .filter(|effect| !effect.nested)
        .cloned()
        .collect::<Vec<_>>();
    let nested_effects = effects
        .iter()
        .filter(|effect| effect.nested)
        .cloned()
        .collect::<Vec<_>>();
    let effects = effects.into_iter();

    let effect_names = effects
        .clone()
        .map(|effect| {
            let ident = effect.ident;
            let ident_str = ident.to_string();
            (ident, ident_str)
        })
        .collect::<Vec<_>>();

    let effect_variants = effects.clone().map(|effect| {
        let effect_ident = &effect.ident;
        let operation = &effect.operation;
        if effect.nested {
            return quote! {
                #effect_ident(#operation)
            };
        }
        quote! {
            #effect_ident(::crux_core::Request<#operation>)
        }
    });

    let match_arms = effects.clone().map(|effect| {
        let effect_ident = &effect.ident;
        if effect.nested {
            return quote! {
                #enum_ident::#effect_ident(effect) => {
                    let (ffi, resolve) = ::crux_core::EffectFFI::serialize::<T>(effect);
                    (#ffi_enum_ident::#effect_ident(ffi), resolve)
                }
            };
        }
        quote! {
            #enum_ident::#effect_ident(request) => request.serialize(#ffi_enum_ident::#effect_ident)
        }
    });

    let from_impls = effects.clone().map(|effect| {
        let effect_ident = &effect.ident;
        let operation = &effect.operation;
        if effect.nested {
            // SPIKE: nested effects. No `From<Request<Op>>` for the child's
            // operations, so that the host and the child can both carry one.
            // A render request of the child stays in this variant. The shell's
            // generated `Core` treats it as a render.
            return quote! {
                impl ::core::convert::From<#operation> for #enum_ident {
                    fn from(effect: #operation) -> Self {
                        Self::#effect_ident(effect)
                    }
                }
            };
        }
        quote! {
            impl From<::crux_core::Request<#operation>> for #enum_ident {
                fn from(value: ::crux_core::Request<#operation>) -> Self {
                    Self::#effect_ident(value)
                }
            }

            impl TryFrom<#enum_ident> for ::crux_core::Request<#operation> {
                type Error = #enum_ident;

                fn try_from(value: #enum_ident) -> Result<Self, Self::Error> {
                    if let #enum_ident::#effect_ident(value) = value {
                        Ok(value)
                    } else {
                        Err(value)
                    }
                }
            }
        }
    });

    let filters = effects.clone().map(|effect| {
        let effect_ident = &effect.ident;
        let effect_ident_str = effect.ident.to_string();
        let effect_ident_snake = effect_ident_str.to_snake_case();
        let operation = &effect.operation;
        let filter_fn = Ident::new(&format!("is_{effect_ident_snake}"), Span::call_site());
        let map_fn = Ident::new(&format!("into_{effect_ident_snake}"), Span::call_site());
        let expect_fn = Ident::new(&format!("expect_{effect_ident_snake}"), Span::call_site());
        let variant_name_arms = effect_names.iter().map(|(effect_ident, effect_ident_str)| {
            quote! {
                #enum_ident::#effect_ident(_) => #effect_ident_str
            }
        });
        // SPIKE: nested effects. The helpers return the child effect.
        let carried = if effect.nested {
            quote! { #operation }
        } else {
            quote! { ::crux_core::Request<#operation> }
        };
        quote! {
            impl #enum_ident {
                pub fn #filter_fn(&self) -> bool {
                    if let #enum_ident::#effect_ident(_) = self {
                        true
                    } else {
                        false
                    }
                }
                pub fn #map_fn(self) -> Option<#carried> {
                    if let #enum_ident::#effect_ident(request) = self {
                        Some(request)
                    } else {
                        None
                    }
                }
            }

            ::crux_core::__crux_core_testing_items! {
                impl #enum_ident {
                    #[doc(hidden)]
                    #[track_caller]
                    pub fn #expect_fn(self) -> #carried {
                        match self {
                            #enum_ident::#effect_ident(request) => request,
                            effect => {
                                let actual = match &effect {
                                    #(#variant_name_arms,)*
                                };

                                panic!("expected {} effect, got {actual}", #effect_ident_str)
                            }
                        }
                    }
                }
            }
        }
    });

    let test_ext_trait_ident = format_ident!("{}TestExt", enum_ident);

    let test_ext_trait_methods = effects.clone().map(|effect| {
        let effect_ident_str = effect.ident.to_string();
        let effect_ident_snake = effect_ident_str.to_snake_case();
        let operation = &effect.operation;
        let expect_fn = Ident::new(&format!("expect_{effect_ident_snake}"), Span::call_site());
        let expect_with_fn = Ident::new(
            &format!("expect_{effect_ident_snake}_with"),
            Span::call_site(),
        );
        let expect_only_fn = Ident::new(
            &format!("expect_only_{effect_ident_snake}"),
            Span::call_site(),
        );
        let expect_only_with_fn = Ident::new(
            &format!("expect_only_{effect_ident_snake}_with"),
            Span::call_site(),
        );
        let resolve_fn = Ident::new(&format!("resolve_{effect_ident_snake}"), Span::call_site());
        if effect.nested {
            // SPIKE: nested effects. Return the child effect. A test then uses
            // the child's own helpers on it. `resolve_` makes no sense here.
            return quote! {
                fn #expect_fn(&mut self) -> #operation;
                fn #expect_only_fn(&mut self) -> #operation;
            };
        }
        quote! {
            fn #expect_fn(&mut self) -> &mut Self;
            fn #expect_with_fn<F>(&mut self, f: F) -> &mut Self
            where
                F: ::core::ops::FnOnce(&#operation);
            fn #expect_only_fn(&mut self);
            fn #expect_only_with_fn<F>(&mut self, f: F)
            where
                F: ::core::ops::FnOnce(&#operation);
            fn #resolve_fn<F>(&mut self, f: F) -> &mut Self
            where
                F: ::core::ops::FnOnce(&#operation)
                    -> <#operation as ::crux_core::capability::Operation>::Output;
        }
    });

    let test_ext_impl_methods = effects.clone().map(|effect| {
        let effect_ident_str = effect.ident.to_string();
        let effect_ident_snake = effect_ident_str.to_snake_case();
        let operation = &effect.operation;
        let expect_fn = Ident::new(&format!("expect_{effect_ident_snake}"), Span::call_site());
        let expect_with_fn = Ident::new(
            &format!("expect_{effect_ident_snake}_with"),
            Span::call_site(),
        );
        let expect_only_fn = Ident::new(
            &format!("expect_only_{effect_ident_snake}"),
            Span::call_site(),
        );
        let expect_only_with_fn = Ident::new(
            &format!("expect_only_{effect_ident_snake}_with"),
            Span::call_site(),
        );
        let resolve_fn = Ident::new(&format!("resolve_{effect_ident_snake}"), Span::call_site());
        let no_more_msg = format!("expected {effect_ident_str} effect but no more effects remain");
        if effect.nested {
            return quote! {
                #[track_caller]
                fn #expect_fn(&mut self) -> #operation {
                    let effect = self.effects().next()
                        .unwrap_or_else(|| panic!(#no_more_msg));
                    effect.#expect_fn()
                }

                #[track_caller]
                fn #expect_only_fn(&mut self) -> #operation {
                    let effect = self.effects().next()
                        .unwrap_or_else(|| panic!(#no_more_msg));
                    let effect = effect.#expect_fn();
                    let remaining_effects = self.effects().count();
                    let remaining_events = self.events().count();
                    assert!(
                        remaining_effects + remaining_events == 0,
                        "expected command to be done, found {remaining_effects} effects and {remaining_events} events",
                    );
                    effect
                }
            };
        }
        quote! {
            #[track_caller]
            fn #expect_fn(&mut self) -> &mut Self {
                let effect = self.effects().next()
                    .unwrap_or_else(|| panic!(#no_more_msg));
                let _ = effect.#expect_fn();
                self
            }

            #[track_caller]
            fn #expect_with_fn<F>(&mut self, f: F) -> &mut Self
            where
                F: ::core::ops::FnOnce(&#operation),
            {
                let effect = self.effects().next()
                    .unwrap_or_else(|| panic!(#no_more_msg));
                let req = effect.#expect_fn();
                f(&req.operation);
                self
            }

            #[track_caller]
            fn #expect_only_fn(&mut self) {
                let effect = self.effects().next()
                    .unwrap_or_else(|| panic!(#no_more_msg));
                let _ = effect.#expect_fn();
                let remaining_effects = self.effects().count();
                let remaining_events = self.events().count();
                assert!(
                    remaining_effects + remaining_events == 0,
                    "expected command to be done, found {remaining_effects} effects and {remaining_events} events",
                );
            }

            #[track_caller]
            fn #expect_only_with_fn<F>(&mut self, f: F)
            where
                F: ::core::ops::FnOnce(&#operation),
            {
                let effect = self.effects().next()
                    .unwrap_or_else(|| panic!(#no_more_msg));
                let req = effect.#expect_fn();
                f(&req.operation);
                let remaining_effects = self.effects().count();
                let remaining_events = self.events().count();
                assert!(
                    remaining_effects + remaining_events == 0,
                    "expected command to be done, found {remaining_effects} effects and {remaining_events} events",
                );
            }

            #[track_caller]
            fn #resolve_fn<F>(&mut self, f: F) -> &mut Self
            where
                F: ::core::ops::FnOnce(&#operation)
                    -> <#operation as ::crux_core::capability::Operation>::Output,
            {
                let effect = self.effects().next()
                    .unwrap_or_else(|| panic!(#no_more_msg));
                let mut req = effect.#expect_fn();
                let output = f(&req.operation);
                req.resolve(output).expect("resolve failed");
                self
            }
        }
    });

    let test_ext = quote! {
        ::crux_core::__crux_core_testing_items! {
            #[doc(hidden)]
            pub trait #test_ext_trait_ident<Event>
            where
                Event: ::core::marker::Send + 'static,
            {
                #(#test_ext_trait_methods)*

                fn then_event<F>(&mut self, f: F) -> &mut Self
                where
                    F: ::core::ops::FnOnce(&Event);
            }

            #[doc(hidden)]
            impl<Event> #test_ext_trait_ident<Event> for ::crux_core::Command<#enum_ident, Event>
            where
                Event: ::core::marker::Send + 'static,
            {
                #(#test_ext_impl_methods)*

                #[track_caller]
                fn then_event<F>(&mut self, f: F) -> &mut Self
                where
                    F: ::core::ops::FnOnce(&Event),
                {
                    let ev = self.events().next()
                        .unwrap_or_else(|| panic!("expected an event but got none"));
                    f(&ev);
                    self
                }
            }
        }
    };

    let type_gen = match typegen_kind {
        TypegenKind::Facet => {
            let effect_gen = own_effects.iter().map(|effect| {
                let operation = &effect.operation;

                quote! {
                    let generator = <#operation>::register_types_facet(generator)
                        .map_err(|err| ::crux_core::type_generation::facet::TypeGenError::Generation(err.to_string()))?;
                }
            });
            // SPIKE: nested effects. Each child registers its own types, in its own
            // namespace, before the host's FFI enum refers to them.
            let nested_gen = nested_effects.iter().map(|effect| {
                let child = &effect.operation;
                quote! {
                    let generator = <#child as ::crux_core::type_generation::facet::Export>::register_types(generator)?;
                }
            });
            let effect_variants_meta = effects.clone().map(|effect| {
                let ident_str = effect.ident.to_string();
                let operation = &effect.operation;
                if effect.nested {
                    return quote! {
                        .nested::<<#operation as ::crux_core::EffectFFI>::Ffi>(#ident_str)?
                    };
                }

                quote! {
                    .variant::<#operation>(#ident_str)?
                }
            });
            quote! {
                #[cfg(feature = "facet_typegen")]
                impl ::crux_core::type_generation::facet::Export for #enum_ident {
                    fn register_types(
                        generator: &mut ::crux_core::type_generation::facet::TypeRegistry,
                    ) -> Result<&mut ::crux_core::type_generation::facet::TypeRegistry, ::crux_core::type_generation::facet::TypeGenError> {
                        use ::crux_core::capability::Operation;
                        // Each operation and its output go in the namespace of the effect,
                        // which refers to them.
                        let generator = generator.register_in_namespace_of::<#ffi_enum_ident>(|generator| {
                            #(#effect_gen)*
                            Ok(generator)
                        })?;
                        #(#nested_gen)*
                        generator
                            .register_type::<#ffi_enum_ident>()
                            .map_err(|err| ::crux_core::type_generation::facet::TypeGenError::Generation(err.to_string()))?;
                        // `TypeRegistry::register_app` registers `Request` and `Requests`,
                        // because a registry can hold them for only one effect.

                        generator
                            .register_effect::<#ffi_enum_ident>()?
                            #(#effect_variants_meta)*
                            .finish();

                        Ok(generator)
                    }
                }
            }
        }
        TypegenKind::None => quote! {},
    };

    let variant_index_arms = effect_names.iter().enumerate().map(|(index, (ident, _))| {
        let index = u8::try_from(index).expect("variant count checked above");
        quote! {
            #enum_ident::#ident(_) => #index
        }
    });

    // The reverse of `variant_index`: a request id carries only the index, so
    // this is what lets an error about one name the effect it claims.
    let variant_name_by_index_arms = effect_names.iter().enumerate().map(|(index, (_, name))| {
        let index = u8::try_from(index).expect("variant count checked above");
        quote! {
            #index => Some(#name)
        }
    });

    let ordered = effects.collect::<Vec<_>>();

    let effect_ffi_derive = if matches!(typegen_kind, TypegenKind::None) {
        quote! {}
    } else if has_nested {
        nested_effect_ffi_impl(
            enum_ident,
            ffi_enum_ident,
            &ordered,
            &match_arms.collect::<Vec<_>>(),
        )
    } else {
        quote! {
            impl crux_core::EffectFFI for #enum_ident {
                type Ffi = #ffi_enum_ident;
                const VARIANT_COUNT: u16 = #variant_count;
                fn variant_index(&self) -> u8 {
                    match self {
                        #(#variant_index_arms ,)*
                    }
                }
                fn variant_name(index: u8) -> Option<&'static str> {
                    match index {
                        #(#variant_name_by_index_arms ,)*
                        _ => None,
                    }
                }
                fn serialize<T: ::crux_core::bridge::FfiFormat>(self) -> (Self::Ffi, ::crux_core::bridge::ResolveSerialized<T>) {
                    match self {
                        #(#match_arms ,)*
                    }
                }
            }
        }
    };

    let attrs = if non_facet_attrs.is_empty() {
        quote! {}
    } else {
        let tokens = non_facet_attrs.iter().map(ToTokens::to_token_stream);
        quote! {
            #(#tokens)*
        }
    };

    let original_enum = quote! {
        #attrs
        pub enum #enum_ident {
            #(#effect_variants ,)*
        }
    };

    quote! {
        #original_enum

        #ffi_enum

        impl crux_core::Effect for #enum_ident {}

        #effect_ffi_derive

        #(#from_impls)*

        #(#filters)*

        #test_ext

        #type_gen

    }
}

/// SPIKE: nested effects. The `EffectFFI` implementation for an effect enum
/// with at least one nested variant.
///
/// The variant indices are flat: each variant of this enum takes one index,
/// and each nested effect takes as many indices as it has variants (its own
/// `VARIANT_COUNT`), in declaration order. The count is not known when the
/// macro runs, so a constant assertion checks the limit of 256.
fn nested_effect_ffi_impl(
    enum_ident: &Ident,
    ffi_enum_ident: &Ident,
    effects: &[Effect],
    match_arms: &[TokenStream],
) -> TokenStream {
    let mut offset = quote! { 0u16 };
    let mut index_arms = Vec::new();
    let mut name_checks = Vec::new();
    for effect in effects {
        let ident = &effect.ident;
        let name = ident.to_string();
        if effect.nested {
            let child = &effect.operation;
            let count = quote! { <#child as ::crux_core::EffectFFI>::VARIANT_COUNT };
            index_arms.push(quote! {
                #enum_ident::#ident(effect) => (#offset) + <u16 as ::core::convert::From<u8>>::from(::crux_core::EffectFFI::variant_index(effect))
            });
            name_checks.push(quote! {
                if ((#offset)..(#offset) + #count).contains(&index) {
                    return <#child as ::crux_core::EffectFFI>::variant_name(
                        ::core::convert::TryFrom::try_from(index - (#offset)).ok()?,
                    );
                }
            });
            offset = quote! { #offset + #count };
        } else {
            index_arms.push(quote! {
                #enum_ident::#ident(_) => #offset
            });
            name_checks.push(quote! {
                if index == (#offset) {
                    return ::core::option::Option::Some(#name);
                }
            });
            offset = quote! { #offset + 1u16 };
        }
    }
    let limit_msg = format!(
        "an effect enum can have at most {MAX_VARIANTS} variants, counting the variants of its nested effects, because the bridge packs the variant index into 8 bits of the request id"
    );
    let max = u16::try_from(MAX_VARIANTS).expect("256 fits in u16");

    quote! {
        const _: () = ::core::assert!(
            <#enum_ident as ::crux_core::EffectFFI>::VARIANT_COUNT <= #max,
            #limit_msg
        );

        impl ::crux_core::EffectFFI for #enum_ident {
            type Ffi = #ffi_enum_ident;
            const VARIANT_COUNT: u16 = #offset;
            #[allow(clippy::cast_possible_truncation)]
            fn variant_index(&self) -> u8 {
                // The constant assertion above keeps every index below 256.
                (match self {
                    #(#index_arms ,)*
                }) as u8
            }
            fn variant_name(index: u8) -> ::core::option::Option<&'static str> {
                let index = <u16 as ::core::convert::From<u8>>::from(index);
                #(#name_checks)*
                ::core::option::Option::None
            }
            fn serialize<T: ::crux_core::bridge::FfiFormat>(self) -> (Self::Ffi, ::crux_core::bridge::ResolveSerialized<T>) {
                match self {
                    #(#match_arms ,)*
                }
            }
        }
    }
}
