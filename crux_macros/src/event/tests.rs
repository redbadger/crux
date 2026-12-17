use proc_macro2::TokenStream;
use quote::quote;

use crate::pretty_print;

use super::macro_impl::event_impl;

fn expand(input: TokenStream) -> String {
    pretty_print(&event_impl(&TokenStream::new(), input))
}

#[test]
fn internal_variants() {
    let actual = expand(quote! {
        #[derive(Debug)]
        pub enum Event {
            Increment,
            Replace(usize, String),
            #[event(internal)]
            Saved(crux_http::Result<crux_http::Response<Count>>),
            /// Doc comments stay on the variant.
            #[event(internal)]
            Loaded { value: Count, at: Instant },
        }
    });

    insta::assert_snapshot!(actual, @r"
    #[derive(::facet::Facet, ::serde::Serialize, ::serde::Deserialize)]
    #[repr(C)]
    #[derive(Debug)]
    pub enum Event {
        Increment,
        Replace(usize, String),
        #[serde(skip)]
        #[facet(skip)]
        Saved(#[facet(opaque)] crux_http::Result<crux_http::Response<Count>>),
        /// Doc comments stay on the variant.
        #[serde(skip)]
        #[facet(skip)]
        Loaded { #[facet(opaque)] value: Count, #[facet(opaque)] at: Instant },
    }
    ");
}

#[test]
fn enum_attributes_pass_through() {
    let actual = expand(quote! {
        #[facet(facet_generate_attrs::namespace = "events")]
        #[serde(rename_all = "camelCase")]
        #[repr(u8)]
        pub enum Event {
            Start,
            #[event(internal)]
            Internal(InternalEvent),
        }
    });

    insta::assert_snapshot!(actual, @r#"
    #[derive(::facet::Facet, ::serde::Serialize, ::serde::Deserialize)]
    #[facet(facet_generate_attrs::namespace = "events")]
    #[serde(rename_all = "camelCase")]
    #[repr(u8)]
    pub enum Event {
        Start,
        #[serde(skip)]
        #[facet(skip)]
        Internal(#[facet(opaque)] InternalEvent),
    }
    "#);
}

#[test]
fn not_an_enum() {
    let actual = expand(quote! {
        pub struct Event {
            count: u32,
        }
    });

    insta::assert_snapshot!(actual, @r#"
    ::core::compile_error! {
        "`#[event]` can only be used on an enum"
    }
    "#);
}

#[test]
fn arguments_on_the_enum() {
    let actual = pretty_print(&event_impl(
        &quote! { internal },
        quote! {
            pub enum Event {
                Start,
            }
        },
    ));

    insta::assert_snapshot!(actual, @r#"
    ::core::compile_error! {
        "`#[event]` takes no arguments; mark each internal variant with `#[event(internal)]`"
    }
    "#);
}

#[test]
fn unknown_marker() {
    let actual = expand(quote! {
        pub enum Event {
            Start,
            #[event(private)]
            Saved(SaveResult),
        }
    });

    insta::assert_snapshot!(actual, @r#"
    ::core::compile_error! {
        "unknown marker `#[event(private)]`; the only marker is `#[event(internal)]`"
    }
    "#);
}

#[test]
fn bare_marker() {
    let actual = expand(quote! {
        pub enum Event {
            Start,
            #[event]
            Saved(SaveResult),
        }
    });

    insta::assert_snapshot!(actual, @r#"
    ::core::compile_error! {
        "unknown marker `#[event]`; the only marker is `#[event(internal)]`"
    }
    "#);
}

#[test]
fn derive_that_the_macro_adds() {
    for derive in [
        quote! { Serialize },
        quote! { serde::Deserialize },
        quote! { ::facet::Facet },
    ] {
        let actual = expand(quote! {
            #[derive(Debug, #derive)]
            pub enum Event {
                Start,
            }
        });

        assert!(
            actual.contains("`#[event]` already derives `")
                && actual.contains("`; remove it from this `derive`"),
            "{actual}"
        );
    }
}
