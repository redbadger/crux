//! Writes minijinja templates to the writer that a plugin hook gets.
//!
//! # Syntax
//!
//! * A line that starts with `%` is a statement, for example `% if with_enum`.
//!   A line that starts with `%#` is a comment. Neither one appears in the
//!   output, and spaces before the `%` have no effect on the output. Thus the
//!   literal text of a template cannot have a line that starts with `%`. An
//!   inserted value can start with one.
//! * `{{ name }}` inserts a value in a line.
//! * If the value is a list of lines (see [`fragment`]), the tag must be alone
//!   on its line. Each line of the list is written at the indent of the tag. An
//!   empty list writes nothing, not even an empty line.
//! * `{{ fail("message") }}` stops with an error. Use it in the `% else` of a
//!   chain of `% elif` branches that must cover every case.
//!
//! # Indentation
//!
//! A template indents its output by four spaces for each level. The writer of
//! the hook has its own indent, and can already be some levels in, so
//! [`write_template`] turns each leading four spaces into one level of the
//! writer.
//!
//! # Errors
//!
//! The compiler does not check a template. If a template uses a field that does
//! not exist, [`write_template`] returns an error, which gives the name of the
//! template and the line.

use std::io;

use facet_generate::generation::indent::{self, IndentConfig, IndentWrite, IndentedWriter};
use minijinja::{
    Environment, Error, ErrorKind, Output, State, UndefinedBehavior,
    syntax::SyntaxConfig,
    value::{Serde, Value, ValueKind},
};
use serde::Serialize;

/// One level of indentation in a template.
const LEVEL: &str = "    ";

/// Marks a list in the rendered text: one mark before the list, and one after
/// each of its lines. No generated source contains this control character.
const MARK: char = '\u{1}';

/// Renders a template with `context` and writes it to `w`, at the current
/// level of `w`.
///
/// `source` is the text of the template, and an error message gives `name` and
/// the line. The output always ends with a newline.
pub fn write_template(
    w: &mut dyn IndentWrite,
    name: &str,
    source: &str,
    context: &impl Serialize,
) -> io::Result<()> {
    let rendered = environment()
        .and_then(|env| {
            env.template_from_named_str(name, source)?
                .render(Serde(context))
        })
        .map_err(io::Error::other)?;

    for line in rendered.lines() {
        match line.split(MARK).collect::<Vec<_>>()[..] {
            [line] => write_line(w, line)?,
            [tag_indent, ref lines @ .., ""] if tag_indent.trim().is_empty() => {
                for line in lines {
                    write_line(w, &format!("{tag_indent}{line}"))?;
                }
            }
            _ => {
                let line = line.replace(MARK, " ");
                return Err(io::Error::other(format!(
                    "a list must be alone on its line: `{}` (in {name})",
                    line.trim()
                )));
            }
        }
    }
    Ok(())
}

fn environment() -> Result<Environment<'static>, Error> {
    let mut env = Environment::new();
    env.set_syntax(
        SyntaxConfig::builder()
            .line_statement_prefix("%")
            .line_comment_prefix("%#")
            .build()?,
    );
    env.set_undefined_behavior(UndefinedBehavior::Strict);
    env.set_formatter(write_value);
    env.add_function("fail", |message: String| -> Result<String, Error> {
        Err(Error::new(ErrorKind::InvalidOperation, message))
    });
    Ok(env)
}

/// Writes the value of a `{{ }}` tag. A list gets a [`MARK`] before it and
/// after each line, and any other value is written as it is.
fn write_value(out: &mut Output, _state: &mut State, value: &Value) -> Result<(), Error> {
    if value.kind() == ValueKind::Seq {
        write!(out, "{MARK}")?;
        for line in value.try_iter()? {
            write!(out, "{line}{MARK}")?;
        }
    } else {
        write!(out, "{value}")?;
    }
    Ok(())
}

/// Writes one line of a rendered template.
///
/// Fewer than four spaces are not a level, so the space before the `*` of a
/// block comment stays in the line.
fn write_line(w: &mut dyn IndentWrite, line: &str) -> io::Result<()> {
    match line.strip_prefix(LEVEL) {
        Some(rest) => indent::indent(w, |w| write_line(w, rest)),
        None => writeln!(w, "{line}"),
    }
}

/// Returns the lines that `write` writes, for a template to insert.
///
/// The lines are indented the way a template is, so that [`write_template`]
/// recognises their levels.
pub fn fragment(
    write: impl FnOnce(&mut dyn IndentWrite) -> io::Result<()>,
) -> io::Result<Vec<String>> {
    let mut buffer = Vec::new();
    write(&mut IndentedWriter::new(
        &mut buffer,
        IndentConfig::Space(LEVEL.len()),
    ))?;
    let text = String::from_utf8(buffer).map_err(io::Error::other)?;
    Ok(text.lines().map(ToString::to_string).collect())
}

#[cfg(test)]
mod tests {
    use std::io::Write as _;

    use facet_generate::generation::typescript::write_doc;
    use minijinja::context;

    use super::*;

    /// Writes a template one level in, then a line at level 0.
    fn render(config: IndentConfig, source: &str, context: &Value) -> io::Result<String> {
        let mut buffer = Vec::new();
        let mut w = IndentedWriter::new(&mut buffer, config);
        indent::indent(&mut w, |w| write_template(w, "test.j2", source, context))?;
        writeln!(w, "after")?;
        Ok(String::from_utf8(buffer).unwrap())
    }

    fn render_error(source: &str, context: &Value) -> String {
        render(IndentConfig::Space(4), source, context)
            .unwrap_err()
            .to_string()
    }

    const EXAMPLE: &str = "
class A {
    %# The doc is a list of lines.
    {{ doc }}
    f() {
        % if with_body
        {{ body }}
        % endif
        {{ empty }}
    }

    g() {}
}
";

    fn example() -> Value {
        let doc = fragment(|w| write_doc(w, &["Does `f`.", "", "Ends with */ here."])).unwrap();
        let body = fragment(|w| {
            write!(w, "if (x) ")?;
            indent::block(w, |w| writeln!(w, "y();"))
        })
        .unwrap();
        context! { doc, body, with_body => true, empty => Vec::<String>::new() }
    }

    #[test]
    fn uses_the_indent_and_the_level_of_the_writer() {
        let expected = "
>class A {
>>/**
>> * Does `f`.
>> *
>> * Ends with *\\/ here.
>> */
>>f() {
>>>if (x) {
>>>>y();
>>>}
>>}

>>g() {}
>}
after
";
        for (config, level) in [(IndentConfig::Space(2), "  "), (IndentConfig::Tab, "\t")] {
            assert_eq!(
                render(config, EXAMPLE, &example()).unwrap(),
                expected.replace('>', level)
            );
        }
    }

    #[test]
    fn a_misspelled_field_is_an_error() {
        let context = context! { method => context! { name => "http" } };
        for source in [
            "\n{{ method.nmae }}",
            "\n% if method.nmae\n% endif",
            "\n% if method.nmae == \"http\"\n% endif",
            "\n% for line in method.nmae\n% endfor",
        ] {
            assert_eq!(
                render_error(source, &context),
                "undefined value (in test.j2:2)"
            );
        }
    }

    #[test]
    fn a_syntax_error_is_an_error() {
        assert_eq!(
            render_error("\n% if x\n", &context! { x => true }),
            "syntax error: unexpected end of input, expected end of block (in test.j2:2)"
        );
    }

    #[test]
    fn a_list_inside_a_line_is_an_error() {
        for source in ["a {{ x }}", "{{ x }};"] {
            let error = render_error(source, &context! { x => ["b", "c"] });
            assert!(
                error.starts_with("a list must be alone on its line: `"),
                "{error}"
            );
            assert!(error.ends_with("` (in test.j2)"), "{error}");
        }
    }

    /// A writer that fails on `}` and counts its levels.
    struct FailOnClose {
        level: usize,
    }

    impl io::Write for FailOnClose {
        fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
            if buf.contains(&b'}') {
                return Err(io::Error::other("cannot write }"));
            }
            Ok(buf.len())
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    impl IndentWrite for FailOnClose {
        fn config(&self) -> IndentConfig {
            IndentConfig::Space(LEVEL.len())
        }

        fn indent(&mut self) {
            self.level += 1;
        }

        fn unindent(&mut self) {
            self.level -= 1;
        }
    }

    #[test]
    fn a_failed_write_restores_the_level() {
        let mut w = FailOnClose { level: 0 };
        let error = write_template(&mut w, "test.j2", EXAMPLE, &example()).unwrap_err();
        assert_eq!(error.to_string(), "cannot write }");
        assert_eq!(w.level, 0);
    }
}
