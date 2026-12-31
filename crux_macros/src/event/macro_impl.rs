use proc_macro2::TokenStream;
use quote::{ToTokens, quote};
use syn::{
    Attribute, Error, Ident, Item, ItemEnum, Meta, Path, Result, Token, parse_quote,
    punctuated::Punctuated, spanned::Spanned,
};

/// The name of the macro, and of the marker on a variant.
const MARKER: &str = "event";

/// The one argument that the marker accepts.
const INTERNAL: &str = "internal";

/// The derives that the macro adds. The user must not also write them.
const DERIVES: [&str; 3] = ["Facet", "Serialize", "Deserialize"];

/// Expands `#[event]` on an enum.
///
/// Returns the rewritten enum, or a `compile_error!` that tells the user what
/// is wrong.
pub fn event_impl(args: &TokenStream, input: TokenStream) -> TokenStream {
    expand(args, input).unwrap_or_else(Error::into_compile_error)
}

fn expand(args: &TokenStream, input: TokenStream) -> Result<TokenStream> {
    if !args.is_empty() {
        return Err(Error::new(
            args.span(),
            "`#[event]` takes no arguments; mark each internal variant with `#[event(internal)]`",
        ));
    }

    let mut item = match syn::parse2::<Item>(input)? {
        Item::Enum(item) => item,
        other => {
            return Err(Error::new(
                other.span(),
                "`#[event]` can only be used on an enum",
            ));
        }
    };

    check_derives(&item.attrs)?;
    mark_internal_variants(&mut item)?;

    let has_repr = item.attrs.iter().any(|attr| attr.path().is_ident("repr"));
    let repr = (!has_repr).then(|| quote! { #[repr(C)] });

    Ok(quote! {
        #[derive(::facet::Facet, ::serde::Serialize, ::serde::Deserialize)]
        #repr
        #item
    })
}

/// Refuses a `derive` of `Facet`, `Serialize` or `Deserialize` that the user
/// wrote below the macro. The macro adds these derives, and a second derive of
/// the same trait gives a conflicting implementation error that does not name
/// the cause.
fn check_derives(attrs: &[Attribute]) -> Result<()> {
    for attr in attrs.iter().filter(|attr| attr.path().is_ident("derive")) {
        let paths = attr.parse_args_with(Punctuated::<Path, Token![,]>::parse_terminated)?;
        for path in paths {
            let Some(last) = path.segments.last() else {
                continue;
            };
            if DERIVES.iter().any(|name| last.ident == name) {
                return Err(Error::new(
                    path.span(),
                    format!(
                        "`#[event]` already derives `{}`; remove it from this `derive`",
                        last.ident
                    ),
                ));
            }
        }
    }
    Ok(())
}

/// Replaces each `#[event(internal)]` marker on a variant with `#[serde(skip)]`
/// and `#[facet(skip)]`, and marks each field of that variant
/// `#[facet(opaque)]`.
fn mark_internal_variants(item: &mut ItemEnum) -> Result<()> {
    for variant in &mut item.variants {
        let mut internal = false;
        let mut attrs = Vec::with_capacity(variant.attrs.len());

        for attr in std::mem::take(&mut variant.attrs) {
            if attr.path().is_ident(MARKER) {
                check_marker(&attr)?;
                internal = true;
            } else {
                attrs.push(attr);
            }
        }
        variant.attrs = attrs;

        if internal {
            variant.attrs.push(parse_quote! { #[serde(skip)] });
            variant.attrs.push(parse_quote! { #[facet(skip)] });
            for field in &mut variant.fields {
                field.attrs.push(parse_quote! { #[facet(opaque)] });
            }
        }
    }
    Ok(())
}

/// Accepts only `#[event(internal)]`.
fn check_marker(attr: &Attribute) -> Result<()> {
    let written = match &attr.meta {
        Meta::List(list) => format!("#[{MARKER}({})]", list.tokens),
        _ => format!("#[{}]", attr.meta.to_token_stream()),
    };
    let error = Error::new(
        attr.span(),
        format!("unknown marker `{written}`; the only marker is `#[{MARKER}({INTERNAL})]`"),
    );

    let Meta::List(list) = &attr.meta else {
        return Err(error);
    };
    match list.parse_args::<Ident>() {
        Ok(ident) if ident == INTERNAL => Ok(()),
        _ => Err(error),
    }
}
