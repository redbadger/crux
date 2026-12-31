//! Joins the names of nested effects at compile time, for [`Effect::NAMES`].
//!
//! SPIKE: nested effects. The `#[effect]` macro cannot see the variants of a
//! child effect, so it cannot write a path such as `Account.Render`. It writes
//! constants that call these functions instead.
//!
//! [`Effect::NAMES`]: super::Effect::NAMES

/// One variant of an effect enum.
pub struct Variant {
    /// The Rust identifier of the variant.
    pub name: &'static str,
    /// The [`NAMES`](super::Effect::NAMES) of the child effect, or `None` if the
    /// variant holds a request.
    pub nested: Option<&'static [&'static str]>,
}

/// The character between two names in a path.
const SEPARATOR: u8 = b'.';

/// Returns the number of names that `variants` give.
#[must_use]
pub const fn count(variants: &[Variant]) -> usize {
    let mut count = 0;
    let mut i = 0;
    while i < variants.len() {
        count += match variants[i].nested {
            Some(names) => names.len(),
            None => 1,
        };
        i += 1;
    }
    count
}

/// Returns the number of bytes in all the paths that `variants` give.
#[must_use]
pub const fn joined_len(variants: &[Variant]) -> usize {
    let mut len = 0;
    let mut i = 0;
    while i < variants.len() {
        if let Some(names) = variants[i].nested {
            let mut j = 0;
            while j < names.len() {
                len += variants[i].name.len() + 1 + names[j].len();
                j += 1;
            }
        }
        i += 1;
    }
    len
}

/// Returns the bytes of all the paths that `variants` give, one after the
/// other. `LEN` must be [`joined_len`] of the same variants.
#[must_use]
pub const fn join<const LEN: usize>(variants: &[Variant]) -> [u8; LEN] {
    let mut joined = [0; LEN];
    let mut at = 0;
    let mut i = 0;
    while i < variants.len() {
        if let Some(names) = variants[i].nested {
            let mut j = 0;
            while j < names.len() {
                at = copy(&mut joined, at, variants[i].name.as_bytes());
                at = copy(&mut joined, at, &[SEPARATOR]);
                at = copy(&mut joined, at, names[j].as_bytes());
                j += 1;
            }
        }
        i += 1;
    }
    joined
}

/// Copies `bytes` into `joined` at the index `at`. Returns the index after them.
const fn copy(joined: &mut [u8], at: usize, bytes: &[u8]) -> usize {
    let mut i = 0;
    while i < bytes.len() {
        joined[at + i] = bytes[i];
        i += 1;
    }
    at + bytes.len()
}

/// Returns the names that `variants` give, in declaration order. A nested
/// variant gives one path for each name of its child effect.
///
/// `COUNT` must be [`count`] of the same variants, and `joined` must be the
/// result of [`join`].
///
/// # Panics
///
/// Panics if `joined` is not the result of [`join`] for the same variants.
#[must_use]
pub const fn names<const COUNT: usize>(
    variants: &[Variant],
    joined: &'static [u8],
) -> [&'static str; COUNT] {
    let mut names = [""; COUNT];
    let mut rest = joined;
    let mut at = 0;
    let mut i = 0;
    while i < variants.len() {
        if let Some(children) = variants[i].nested {
            let mut j = 0;
            while j < children.len() {
                let (path, after) = rest.split_at(variants[i].name.len() + 1 + children[j].len());
                names[at] = match core::str::from_utf8(path) {
                    Ok(path) => path,
                    Err(_) => panic!("a path is made of whole names"),
                };
                rest = after;
                at += 1;
                j += 1;
            }
        } else {
            names[at] = variants[i].name;
            at += 1;
        }
        i += 1;
    }
    names
}

/// Returns the path in `names` that is `variant`, the separator and `child`.
///
/// If `names` does not hold the path, the result is `variant`. This occurs when
/// the child effect has a hand-written `Effect` implementation with no `NAMES`.
#[must_use]
pub fn path(names: &'static [&'static str], variant: &'static str, child: &str) -> &'static str {
    names
        .iter()
        .find(|name| {
            name.strip_prefix(variant)
                .and_then(|rest| rest.strip_prefix(char::from(SEPARATOR)))
                == Some(child)
        })
        .copied()
        .unwrap_or(variant)
}

#[cfg(test)]
mod tests {
    use super::*;

    const CHILD: &[&str] = &["Render", "Profile.GetAvatar"];
    const VARIANTS: &[Variant] = &[
        Variant {
            name: "Render",
            nested: None,
        },
        Variant {
            name: "Account",
            nested: Some(CHILD),
        },
        Variant {
            name: "HandWritten",
            nested: Some(&[]),
        },
        Variant {
            name: "Http",
            nested: None,
        },
    ];
    const JOINED: &[u8] = &join::<{ joined_len(VARIANTS) }>(VARIANTS);
    const NAMES: &[&str] = &names::<{ count(VARIANTS) }>(VARIANTS, JOINED);

    #[test]
    fn each_name_of_a_child_becomes_a_path() {
        assert_eq!(
            NAMES,
            [
                "Render",
                "Account.Render",
                "Account.Profile.GetAvatar",
                "Http"
            ]
        );
    }

    #[test]
    fn a_path_is_found_by_its_variant_and_the_name_in_the_child() {
        assert_eq!(path(NAMES, "Account", "Render"), "Account.Render");
        assert_eq!(
            path(NAMES, "Account", "Profile.GetAvatar"),
            "Account.Profile.GetAvatar"
        );
    }

    #[test]
    fn a_child_with_no_names_gives_the_name_of_the_variant() {
        assert_eq!(path(NAMES, "HandWritten", "Anything"), "HandWritten");
    }
}
