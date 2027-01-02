use heck::{ToSnakeCase, ToUpperCamelCase};
use proc_macro2::{Span, TokenStream};
use quote::{ToTokens, format_ident, quote};
use syn::{
    Attribute, Ident, ItemEnum, LitStr, Token, Type, ext::IdentExt as _, parse::ParseStream,
};

#[derive(Clone)]
struct Effect {
    ident: Ident,
    /// The operation type, or for a nested variant, the child effect type.
    operation: Type,
    /// The `#[cfg]` attributes of the variant. They are copied to each item, match
    /// arm and statement generated for the variant, so that they are removed
    /// together by the compiler.
    cfgs: Vec<Attribute>,
    /// SPIKE: nested effects. The arguments of `#[effect(nested)]`, if the
    /// variant has it. A nested variant holds a child effect enum, not a
    /// `Request<Op>`.
    nested: Option<Nested>,
    /// The handler group from `#[typegen(group = "Name")]` on the variant, or
    /// `None`.
    group: Option<String>,
}

impl Effect {
    const fn is_nested(&self) -> bool {
        self.nested.is_some()
    }
}

/// SPIKE: nested effects. The arguments of `#[effect(nested)]` on a variant.
#[derive(Clone)]
struct Nested {
    /// The child app, from `app = <type>`. Its `Event` and `ViewModel` go in
    /// the namespace of the child effect.
    app: Option<Type>,
    /// The namespace of the child effect, from `namespace = "..."`. The default
    /// is the name of the variant.
    namespace: LitStr,
}

/// SPIKE: nested effects. Parses the `#[effect(...)]` attribute of a variant,
/// if it has one.
///
/// The forms are `nested`, `nested(app = <type>)`, `nested(namespace = "...")`
/// and `nested(app = <type>, namespace = "...")`.
///
/// # Errors
/// Returns a `syn::Error` if the attribute is not one of these forms, or if a
/// variant has more than one `#[effect(...)]` attribute.
fn parse_variant_attrs(variant: &syn::Variant) -> syn::Result<Option<Nested>> {
    let mut nested = None;
    for attr in variant
        .attrs
        .iter()
        .filter(|attr| attr.path().is_ident("effect"))
    {
        if nested.is_some() {
            return Err(syn::Error::new_spanned(
                attr,
                "a variant can have only one `#[effect(...)]` attribute",
            ));
        }
        let syn::Meta::List(list) = &attr.meta else {
            return Err(syn::Error::new_spanned(
                attr,
                "expected `#[effect(nested)]` or `#[effect(nested(...))]`",
            ));
        };
        nested = Some(list.parse_args_with(|input: ParseStream| parse_nested(input, variant))?);
    }
    Ok(nested)
}

/// SPIKE: nested effects. Parses `nested` or `nested(...)`, the arguments of the
/// `#[effect(...)]` attribute of `variant`.
fn parse_nested(input: ParseStream, variant: &syn::Variant) -> syn::Result<Nested> {
    let keyword: Ident = input.parse().map_err(|e| {
        syn::Error::new(
            e.span(),
            "expected `nested` (the only argument of `#[effect(...)]` on a variant)",
        )
    })?;
    if keyword != "nested" {
        return Err(syn::Error::new_spanned(
            &keyword,
            format!(
                "unknown argument `{keyword}`: `#[effect(...)]` on a variant takes only `nested`"
            ),
        ));
    }

    let mut app = None;
    let mut namespace = None;
    if !input.is_empty() {
        let content;
        syn::parenthesized!(content in input);
        while !content.is_empty() {
            let key: Ident = content.parse()?;
            if key == "app" {
                if app.is_some() {
                    return Err(syn::Error::new_spanned(&key, "duplicate argument `app`"));
                }
                app = Some(parse_value::<Type>(&content, "app = <type>")?);
            } else if key == "namespace" {
                if namespace.is_some() {
                    return Err(syn::Error::new_spanned(
                        &key,
                        "duplicate argument `namespace`",
                    ));
                }
                namespace = Some(parse_value::<LitStr>(&content, "namespace = \"...\"")?);
            } else {
                return Err(syn::Error::new_spanned(
                    &key,
                    format!(
                        "unknown argument `{key}`: `nested(...)` takes `app = <type>` and `namespace = \"...\"`"
                    ),
                ));
            }
            if content.is_empty() {
                break;
            }
            content.parse::<Token![,]>()?;
        }
    }
    if !input.is_empty() {
        return Err(input.error("unexpected input after `nested`"));
    }

    let namespace =
        namespace.unwrap_or_else(|| LitStr::new(&variant.ident.to_string(), variant.ident.span()));
    Ok(Nested { app, namespace })
}

/// SPIKE: nested effects. Parses `= <value>` after a key of `nested(...)`.
/// `form` is the form of the argument, for the error message.
fn parse_value<T: syn::parse::Parse>(input: ParseStream, form: &str) -> syn::Result<T> {
    input
        .parse::<Token![=]>()
        .and_then(|_| input.parse::<T>())
        .map_err(|e| syn::Error::new(e.span(), format!("expected `{form}`")))
}

/// The attribute that changes only the generated shell code.
const TYPEGEN: &str = "typegen";

/// Reads `#[typegen(group = "Name")]` from the attributes of a variant.
///
/// The group name becomes part of a type name in each shell language
/// (`<Name>Handler`), so it must be in upper camel case.
///
/// A `nested` variant cannot be in a group, because its child effect already has
/// a handler of its own.
fn variant_group(attrs: &[Attribute], nested: bool) -> syn::Result<Option<String>> {
    let mut group: Option<String> = None;
    for attr in attrs.iter().filter(|attr| attr.path().is_ident(TYPEGEN)) {
        if nested {
            return Err(syn::Error::new_spanned(
                attr,
                "a nested effect cannot be in a group, because it already has a handler of its own",
            ));
        }
        let mut empty = true;
        attr.parse_nested_meta(|meta| {
            empty = false;
            if !meta.path.is_ident("group") {
                let key = meta
                    .path
                    .get_ident()
                    .map_or_else(|| "?".to_string(), ToString::to_string);
                return Err(meta.error(format!(
                    "unknown key `{key}` in `#[typegen(...)]`, expected `group = \"Name\"`"
                )));
            }
            let value: LitStr = meta.value()?.parse()?;
            let name = value.value();
            if !is_upper_camel_case(&name) {
                let suggestion = Some(name.to_upper_camel_case())
                    .filter(|suggestion| is_upper_camel_case(suggestion))
                    .unwrap_or_else(|| "Store".to_string());
                return Err(syn::Error::new(
                    value.span(),
                    format!(
                        "the group name `{name}` is not in upper camel case. A group name becomes part of a type name in the shell (`<Name>Handler`), so use a name such as \"{suggestion}\""
                    ),
                ));
            }
            if group.is_some() {
                return Err(syn::Error::new(
                    value.span(),
                    "a variant can be in only one group",
                ));
            }
            group = Some(name);
            Ok(())
        })?;
        if empty {
            return Err(syn::Error::new_spanned(
                attr,
                "`#[typegen()]` is empty, expected `#[typegen(group = \"Name\")]`",
            ));
        }
    }
    Ok(group)
}

/// Whether `name` is an ASCII identifier in upper camel case, such as `Store`
/// or `Http2`. `HTTP` is not, because two group names that differ only in
/// case would give the same parameter name in the shell.
fn is_upper_camel_case(name: &str) -> bool {
    name.chars().next().is_some_and(|c| c.is_ascii_uppercase())
        && name.chars().all(|c| c.is_ascii_alphanumeric())
        && name == name.to_upper_camel_case()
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
    let facet_typegen = matches!(typegen_kind, TypegenKind::Facet);
    let enum_ident_str = enum_ident.to_string();

    // SPIKE: nested effects. The `#[effect(nested(...))]` arguments of each
    // variant, in declaration order.
    let nested_args = match input
        .variants
        .iter()
        .map(parse_variant_attrs)
        .collect::<syn::Result<Vec<_>>>()
    {
        Ok(nested_args) => nested_args,
        Err(error) => return error.to_compile_error(),
    };

    let mut errors: Vec<TokenStream> = Vec::new();

    // `#[typegen(...)]` belongs on a variant. On the enum, rustc would report
    // an unknown attribute, so report something clearer and drop it.
    for attr in attrs.iter().filter(|attr| attr.path().is_ident(TYPEGEN)) {
        errors.push(
            syn::Error::new_spanned(
                attr,
                "`#[typegen(...)]` goes on a variant of the effect enum, not on the enum",
            )
            .to_compile_error(),
        );
    }

    // Separate facet attributes from other attributes
    let (facet_attrs, non_facet_attrs): (Vec<_>, Vec<_>) = attrs
        .iter()
        .filter(|attr| !attr.path().is_ident(TYPEGEN))
        .partition(|attr| attr.path().is_ident("facet"));

    let mut ffi_enum = input.clone();
    ffi_enum.ident = format_ident!("{}Ffi", enum_ident);
    ffi_enum.attrs = vec![];
    // SPIKE: nested effects. A nested variant carries the child's FFI enum.
    for (variant, nested) in ffi_enum.variants.iter_mut().zip(&nested_args) {
        variant.attrs.retain(|attr| !attr.path().is_ident("effect"));
        if nested.is_some()
            && let Some(field) = variant.fields.iter_mut().next()
        {
            let child = field.ty.clone();
            field.ty = syn::parse_quote!(<#child as ::crux_core::EffectFFI>::Ffi);
        }
    }
    // `#[typegen(...)]` changes only the generated shell code, and rustc does
    // not know it, so no enum that this macro emits carries it.
    for variant in &mut ffi_enum.variants {
        variant.attrs.retain(|attr| !attr.path().is_ident(TYPEGEN));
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

    let effects = input
        .variants
        .into_iter()
        .zip(nested_args)
        .map(|(variant, nested)| {
            let group = if facet_typegen {
                variant_group(&variant.attrs, nested.is_some()).unwrap_or_else(|error| {
                    errors.push(error.to_compile_error());
                    None
                })
            } else {
                // Only type generation reads a group, so without it the
                // attribute would do nothing.
                for attr in variant
                    .attrs
                    .iter()
                    .filter(|attr| attr.path().is_ident(TYPEGEN))
                {
                    errors.push(
                        syn::Error::new_spanned(
                            attr,
                            "`#[typegen(group = ...)]` needs `#[effect(facet_typegen)]`",
                        )
                        .to_compile_error(),
                    );
                }
                None
            };
            let ident = variant.ident;
            let cfgs = variant
                .attrs
                .into_iter()
                .filter(|attr| attr.path().is_ident("cfg"))
                .collect();
            let operation = variant
                .fields
                .into_iter()
                .next()
                .expect("each variant is expected to be a tuple with one field")
                .ty;
            Effect {
                ident,
                operation,
                cfgs,
                nested,
                group,
            }
        });
    let effects = effects.collect::<Vec<_>>();
    let has_nested = effects.iter().any(Effect::is_nested);
    let own_effects = effects
        .iter()
        .filter(|effect| !effect.is_nested())
        .cloned()
        .collect::<Vec<_>>();
    let nested_effects = effects
        .iter()
        .filter(|effect| effect.is_nested())
        .cloned()
        .collect::<Vec<_>>();
    let effects = effects.into_iter();

    let effect_names = effects
        .clone()
        .map(|effect| {
            let ident = effect.ident;
            let ident_str = ident.to_string();
            (ident, ident_str, effect.cfgs)
        })
        .collect::<Vec<_>>();

    let effect_variants = effects.clone().map(|effect| {
        let effect_ident = &effect.ident;
        let operation = &effect.operation;
        let cfgs = &effect.cfgs;
        if effect.is_nested() {
            return quote! {
                #(#cfgs)*
                #effect_ident(#operation)
            };
        }
        quote! {
            #(#cfgs)*
            #effect_ident(::crux_core::Request<#operation>)
        }
    });

    let match_arms = effects.clone().map(|effect| {
        let effect_ident = &effect.ident;
        let cfgs = &effect.cfgs;
        if effect.is_nested() {
            return quote! {
                #(#cfgs)*
                #enum_ident::#effect_ident(effect) => {
                    let (ffi, resolve) = ::crux_core::EffectFFI::serialize::<T>(effect);
                    (#ffi_enum_ident::#effect_ident(ffi), resolve)
                }
            };
        }
        quote! {
            #(#cfgs)*
            #enum_ident::#effect_ident(request) => request.serialize(#ffi_enum_ident::#effect_ident)
        }
    });

    let from_impls = effects.clone().map(|effect| {
        let effect_ident = &effect.ident;
        let operation = &effect.operation;
        let cfgs = &effect.cfgs;
        if effect.is_nested() {
            // SPIKE: nested effects. No `From<Request<Op>>` for the child's
            // operations, so that the host and the child can both carry one.
            // A render request of the child stays in this variant. The shell's
            // generated `Core` treats it as a render.
            return quote! {
                #(#cfgs)*
                impl ::core::convert::From<#operation> for #enum_ident {
                    fn from(effect: #operation) -> Self {
                        Self::#effect_ident(effect)
                    }
                }
            };
        }
        quote! {
            #(#cfgs)*
            impl From<::crux_core::Request<#operation>> for #enum_ident {
                fn from(value: ::crux_core::Request<#operation>) -> Self {
                    Self::#effect_ident(value)
                }
            }

            #(#cfgs)*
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
        let cfgs = &effect.cfgs;
        let variant_name_arms =
            effect_names
                .iter()
                .map(|(effect_ident, effect_ident_str, cfgs)| {
                    quote! {
                        #(#cfgs)*
                        #enum_ident::#effect_ident(_) => #effect_ident_str
                    }
                });
        // SPIKE: nested effects. The helpers return the child effect.
        let carried = if effect.is_nested() {
            quote! { #operation }
        } else {
            quote! { ::crux_core::Request<#operation> }
        };
        quote! {
            #(#cfgs)*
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

            #(#cfgs)*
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
        let cfgs = &effect.cfgs;
        if effect.is_nested() {
            // SPIKE: nested effects. Return the child effect. A test then uses
            // the child's own helpers on it. `resolve_` makes no sense here.
            return quote! {
                #(#cfgs)*
                fn #expect_fn(&mut self) -> #operation;
                #(#cfgs)*
                fn #expect_only_fn(&mut self) -> #operation;
            };
        }
        quote! {
            #(#cfgs)*
            fn #expect_fn(&mut self) -> &mut Self;
            #(#cfgs)*
            fn #expect_with_fn<F>(&mut self, f: F) -> &mut Self
            where
                F: ::core::ops::FnOnce(&#operation);
            #(#cfgs)*
            fn #expect_only_fn(&mut self);
            #(#cfgs)*
            fn #expect_only_with_fn<F>(&mut self, f: F)
            where
                F: ::core::ops::FnOnce(&#operation);
            #(#cfgs)*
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
        let cfgs = &effect.cfgs;
        if effect.is_nested() {
            return quote! {
                #(#cfgs)*
                #[track_caller]
                fn #expect_fn(&mut self) -> #operation {
                    let effect = self.effects().next()
                        .unwrap_or_else(|| panic!(#no_more_msg));
                    effect.#expect_fn()
                }

                #(#cfgs)*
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
            #(#cfgs)*
            #[track_caller]
            fn #expect_fn(&mut self) -> &mut Self {
                let effect = self.effects().next()
                    .unwrap_or_else(|| panic!(#no_more_msg));
                let _ = effect.#expect_fn();
                self
            }

            #(#cfgs)*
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

            #(#cfgs)*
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

            #(#cfgs)*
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

            #(#cfgs)*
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

                let cfgs = &effect.cfgs;

                quote! {
                    #(#cfgs)*
                    let generator = <#operation>::register_types_facet(generator)?;
                }
            });
            // SPIKE: nested effects. Pin the types of each child to its namespace,
            // then the types of the children of the child, at every depth.
            // `TypeRegistry::register_app` calls `pin_types` before it registers
            // anything, so the pins come before any registration can reach the
            // pinned types.
            let nested_pins = nested_effects.iter().map(|effect| {
                let child = &effect.operation;
                let Some(Nested { app, namespace }) = &effect.nested else {
                    unreachable!("the nested effects all have arguments");
                };
                let app_pins = app.as_ref().map(|app| {
                    quote! {
                        generator.pin_in_namespace::<<#app as ::crux_core::App>::Event>(#namespace, ::core::any::type_name::<<#app as ::crux_core::App>::Event>())?;
                        generator.pin_in_namespace::<<#app as ::crux_core::App>::ViewModel>(#namespace, ::core::any::type_name::<<#app as ::crux_core::App>::ViewModel>())?;
                    }
                });
                let cfgs = &effect.cfgs;
                let pins = quote! {
                    // The message of an error names the child effect, which the user wrote,
                    // not its FFI enum.
                    generator.pin_in_namespace::<<#child as ::crux_core::EffectFFI>::Ffi>(#namespace, ::core::any::type_name::<#child>())?;
                    #app_pins
                    <#child as ::crux_core::type_generation::facet::Export>::pin_types(generator)?;
                };
                if cfgs.is_empty() {
                    pins
                } else {
                    quote! {
                        #(#cfgs)*
                        {
                            #pins
                        }
                    }
                }
            });
            let pin_types = has_nested.then(|| {
                quote! {
                    fn pin_types(
                        generator: &mut ::crux_core::type_generation::facet::TypeRegistry,
                    ) -> Result<&mut ::crux_core::type_generation::facet::TypeRegistry, ::crux_core::type_generation::facet::TypeGenError> {
                        #(#nested_pins)*
                        Ok(generator)
                    }
                }
            });
            // A direct call of `register_types`, with no `register_app`, pins too.
            let call_pin_types = has_nested.then(|| {
                quote! {
                    let generator = Self::pin_types(generator)?;
                }
            });
            // SPIKE: nested effects. Each child registers its own types, in its own
            // namespace, before the host's FFI enum refers to them.
            let nested_gen = nested_effects.iter().map(|effect| {
                let child = &effect.operation;
                let cfgs = &effect.cfgs;
                quote! {
                    #(#cfgs)*
                    let generator = <#child as ::crux_core::type_generation::facet::Export>::register_types(generator)?;
                }
            });
            let effect_variants_meta = effects.clone().map(|effect| {
                let ident_str = effect.ident.to_string();
                let operation = &effect.operation;
                let cfgs = &effect.cfgs;
                if effect.is_nested() {
                    return quote! {
                        #(#cfgs)*
                        let effect = effect.nested::<<#operation as ::crux_core::EffectFFI>::Ffi>(#ident_str)?;
                    };
                }

                let group = effect.group.as_ref().map(|group| quote! { .group(#group) });

                quote! {
                    #(#cfgs)*
                    let effect = effect.variant::<#operation>(#ident_str)? #group;
                }
            });
            quote! {
                #[cfg(feature = "facet_typegen")]
                impl ::crux_core::type_generation::facet::Export for #enum_ident {
                    #pin_types

                    fn register_types(
                        generator: &mut ::crux_core::type_generation::facet::TypeRegistry,
                    ) -> Result<&mut ::crux_core::type_generation::facet::TypeRegistry, ::crux_core::type_generation::facet::TypeGenError> {
                        use ::crux_core::capability::Operation;
                        #call_pin_types
                        // Each operation and its output go in the namespace of the effect,
                        // which refers to them.
                        let generator = generator.register_in_namespace_of::<#ffi_enum_ident>(|generator| {
                            #(#effect_gen)*
                            Ok(generator)
                        })?;
                        #(#nested_gen)*
                        generator.register_type::<#ffi_enum_ident>()?;
                        // `TypeRegistry::register_app` registers `Request` and `Requests`,
                        // because a registry can hold them for only one effect.

                        let effect = generator.register_effect::<#ffi_enum_ident>()?;
                        #(#effect_variants_meta)*
                        effect.finish();

                        Ok(generator)
                    }
                }
            }
        }
        TypegenKind::None => quote! {},
    };

    // The index is the position of the variant in the source. Variants removed by
    // `#[cfg]` are counted too, because the macro cannot evaluate `#[cfg]`.
    // The index is used only in request ids, where a gap is harmless. The shells
    // use a different index, from serde and facet, which has no gaps.
    let variant_index_arms = effect_names
        .iter()
        .enumerate()
        .map(|(index, (ident, _, cfgs))| {
            let index = u8::try_from(index).expect("variant count checked above");
            quote! {
                #(#cfgs)*
                #enum_ident::#ident(_) => #index
            }
        });

    // The reverse of `variant_index`: a request id carries only the index, so
    // this is what lets an error about one name the effect it claims.
    let variant_name_by_index_arms =
        effect_names
            .iter()
            .enumerate()
            .map(|(index, (ident, _, cfgs))| {
                // The same name as `Effect::name`, which has no `r#` prefix.
                let name = ident.unraw().to_string();
                let index = u8::try_from(index).expect("variant count checked above");
                quote! {
                    #(#cfgs)*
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

    // SPIKE: nested effects. With `nested(app = A)`, the variant must hold the
    // effect of `A`. Otherwise the pins would put the types of a different app in
    // the namespace of the child effect.
    let app_checks = ordered.iter().filter_map(|effect| {
        let app = effect.nested.as_ref()?.app.as_ref()?;
        let child = &effect.operation;
        let cfgs = &effect.cfgs;
        Some(quote! {
            #(#cfgs)*
            const _: () = {
                fn the_variant_must_hold_the_effect_of_the_nested_app<A, E>()
                where
                    A: ::crux_core::App<Effect = E>,
                {
                }
                let _ = the_variant_must_hold_the_effect_of_the_nested_app::<#app, #child>;
            };
        })
    });
    let app_checks = app_checks.collect::<Vec<_>>();

    let attrs = if non_facet_attrs.is_empty() {
        quote! {}
    } else {
        let tokens = non_facet_attrs.iter().map(ToTokens::to_token_stream);
        quote! {
            #(#tokens)*
        }
    };

    let names = effect_names_const(&ordered, has_nested);

    let name_arms = ordered.iter().map(|effect| {
        let ident = &effect.ident;
        let name = ident.unraw().to_string();
        let cfgs = &effect.cfgs;
        if effect.is_nested() {
            // SPIKE: nested effects. The name is the path to the variant of the
            // child effect.
            return quote! {
                #(#cfgs)*
                Self::#ident(ref effect) => ::crux_core::__effect_names::path(
                    <Self as ::crux_core::Effect>::NAMES,
                    #name,
                    ::crux_core::Effect::name(effect),
                )
            };
        }
        quote! {
            #(#cfgs)*
            Self::#ident(_) => #name
        }
    });

    let kind_arms = ordered.iter().map(|effect| {
        let ident = &effect.ident;
        let cfgs = &effect.cfgs;
        if effect.is_nested() {
            // SPIKE: nested effects. The child effect holds the request.
            return quote! {
                #(#cfgs)*
                Self::#ident(ref effect) => ::crux_core::Effect::kind(effect)
            };
        }
        quote! {
            #(#cfgs)*
            Self::#ident(ref request) => request.handle.kind()
        }
    });

    let original_enum = quote! {
        #attrs
        pub enum #enum_ident {
            #(#effect_variants ,)*
        }
    };

    // `name` and `kind` match on `*self`, because the enum can have no variants, in
    // the source or after `#[cfg]`. A reference is never uninhabited, so an empty
    // match on `self` does not compile.
    quote! {
        #(#errors)*

        #original_enum

        #ffi_enum

        impl crux_core::Effect for #enum_ident {
            #names

            fn name(&self) -> &'static str {
                match *self {
                    #(#name_arms,)*
                }
            }

            fn kind(&self) -> ::crux_core::OperationKind {
                match *self {
                    #(#kind_arms,)*
                }
            }
        }

        #effect_ffi_derive

        #(#app_checks)*

        #(#from_impls)*

        #(#filters)*

        #test_ext

        #type_gen

    }
}

/// SPIKE: nested effects. The `NAMES` constant of the `Effect` implementation.
///
/// The names of a child effect are not known when the macro runs. An enum with a
/// nested variant thus joins them in constant expressions.
fn effect_names_const(effects: &[Effect], has_nested: bool) -> TokenStream {
    let names = effects.iter().map(|effect| {
        let name = effect.ident.unraw().to_string();
        let cfgs = &effect.cfgs;
        if !has_nested {
            return quote! {
                #(#cfgs)*
                #name
            };
        }
        let nested = if effect.is_nested() {
            let child = &effect.operation;
            quote! { ::core::option::Option::Some(<#child as ::crux_core::Effect>::NAMES) }
        } else {
            quote! { ::core::option::Option::None }
        };
        quote! {
            #(#cfgs)*
            ::crux_core::__effect_names::Variant { name: #name, nested: #nested }
        }
    });

    if !has_nested {
        return quote! {
            const NAMES: &'static [&'static str] = &[#(#names,)*];
        };
    }
    quote! {
        const NAMES: &'static [&'static str] = {
            const VARIANTS: &[::crux_core::__effect_names::Variant] = &[#(#names,)*];
            const JOINED: &[u8] = &::crux_core::__effect_names::join::<{
                ::crux_core::__effect_names::joined_len(VARIANTS)
            }>(VARIANTS);
            &::crux_core::__effect_names::names::<{
                ::crux_core::__effect_names::count(VARIANTS)
            }>(VARIANTS, JOINED)
        };
    }
}

/// SPIKE: nested effects. The `EffectFFI` implementation for an effect enum
/// with at least one nested variant.
///
/// The variant indices are flat: each variant of this enum takes one index,
/// and each nested effect takes as many indices as it has variants (its own
/// `VARIANT_COUNT`), in declaration order. The count is not known when the
/// macro runs, so a constant assertion checks the limit of 256.
///
/// A nested variant removed by `#[cfg]` takes no indices, because its child
/// effect can be missing from the build. Any other removed variant still takes
/// one, as it does in an enum with no nested variants.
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
        let name = ident.unraw().to_string();
        let cfgs = &effect.cfgs;
        if effect.is_nested() {
            let child = &effect.operation;
            let count = quote! { <#child as ::crux_core::EffectFFI>::VARIANT_COUNT };
            index_arms.push(quote! {
                #(#cfgs)*
                #enum_ident::#ident(effect) => (#offset) + <u16 as ::core::convert::From<u8>>::from(::crux_core::EffectFFI::variant_index(effect))
            });
            name_checks.push(quote! {
                #(#cfgs)*
                if ((#offset)..(#offset) + #count).contains(&index) {
                    let child = <#child as ::crux_core::EffectFFI>::variant_name(
                        ::core::convert::TryFrom::try_from(index - (#offset)).ok()?,
                    )?;
                    return ::core::option::Option::Some(::crux_core::__effect_names::path(
                        <Self as ::crux_core::Effect>::NAMES,
                        #name,
                        child,
                    ));
                }
            });
            offset = if cfgs.is_empty() {
                quote! { #offset + #count }
            } else {
                quote! {
                    #offset + {
                        #[allow(unused_variables)]
                        let count = 0u16;
                        #(#cfgs)*
                        let count = #count;
                        count
                    }
                }
            };
        } else {
            index_arms.push(quote! {
                #(#cfgs)*
                #enum_ident::#ident(_) => #offset
            });
            name_checks.push(quote! {
                #(#cfgs)*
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
