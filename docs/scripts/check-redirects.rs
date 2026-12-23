#!/usr/bin/env -S cargo +nightly -Zscript
---
[package]
edition = "2024"
---
//! Fail if a redirect in `book.toml` leads to a page that the book does not have.
//!
//! mdBook writes a redirect without checking its target, and the link checker
//! does not look at redirects. A moved or deleted page therefore turns an old
//! link into a 404 without an error.
//!
//! The pages of the book are the ones that `src/SUMMARY.md` links to. A target
//! resolves relative to the old page. A target on another site is not checked.
//!
//! The script needs a nightly Rust toolchain, because cargo runs single-file
//! scripts only on nightly (`-Zscript`):
//!
//!     just check-redirects        (from docs/)
//!     ./scripts/check-redirects.rs

use std::collections::BTreeSet;
use std::fs;
use std::path::Path;
use std::process::ExitCode;

const ERROR: &str = "\x1b[1;31m";
const NORMAL: &str = "\x1b[0m";

fn main() -> ExitCode {
    // The script is in docs/scripts, and book.toml is in docs.
    let docs = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("the script is in docs/scripts");
    let config = fs::read_to_string(docs.join("book.toml")).expect("cannot read book.toml");
    let summary = fs::read_to_string(docs.join("src/SUMMARY.md")).expect("cannot read SUMMARY.md");

    let pages = pages(&summary);
    let redirects = redirects(&config);

    let mut failed = false;
    for (from, to) in &redirects {
        if let Some(message) = check(&pages, from, to) {
            println!("  {ERROR}✗ {message}{NORMAL}");
            failed = true;
        }
    }

    if redirects.is_empty() {
        println!("  {ERROR}✗ found no redirects. Has the table in book.toml moved?{NORMAL}");
        failed = true;
    }
    if !failed {
        println!("  ✓ {} redirects resolve", redirects.len());
    }
    ExitCode::from(u8::from(failed))
}

/// The HTML path of each page that the summary links to.
fn pages(summary: &str) -> BTreeSet<String> {
    summary
        .lines()
        .filter_map(|line| {
            let (_, link) = line.split_once("](")?;
            let (path, _) = link.split_once(".md)")?;
            Some(format!("{}.html", path.trim_start_matches("./")))
        })
        .collect()
}

/// The old page and the target of each line in `[output.html.redirect]`.
fn redirects(config: &str) -> Vec<(&str, &str)> {
    config
        .lines()
        .skip_while(|line| line.trim() != "[output.html.redirect]")
        .skip(1)
        .take_while(|line| !line.starts_with('['))
        .filter_map(|line| {
            let (from, to) = line.split_once('=')?;
            Some((from.trim().trim_matches('"'), to.trim().trim_matches('"')))
        })
        .collect()
}

/// Return an error message if the redirect does not work.
fn check(pages: &BTreeSet<String>, from: &str, to: &str) -> Option<String> {
    let from = from.trim_start_matches('/');
    if pages.contains(from) {
        return Some(format!("{from} redirects to {to}, but {from} is a page"));
    }
    if to.contains("://") {
        return None;
    }
    let path = to.split('#').next().unwrap_or(to);
    let found = resolve(from, path).is_some_and(|target| pages.contains(&target));
    (!found).then(|| format!("{from} redirects to {to}, which does not exist"))
}

/// Resolve `to` relative to the page `from`. `None` if it leaves the book.
fn resolve(from: &str, to: &str) -> Option<String> {
    let mut parts: Vec<&str> = from.split('/').collect();
    parts.pop();
    for part in to.split('/') {
        match part {
            "." => {}
            ".." => {
                parts.pop()?;
            }
            _ => parts.push(part),
        }
    }
    Some(parts.join("/"))
}
