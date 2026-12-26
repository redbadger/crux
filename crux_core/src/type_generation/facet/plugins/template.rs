//! Writes askama templates to the writer that a plugin hook gets.
//!
//! A template indents its output by four spaces for each level. The writer of
//! the hook has its own indent, and can already be some levels in, so
//! [`write_template`] turns each leading four spaces into one level of the
//! writer.
//!
//! In a template, a tag that starts with `{%-` removes the whitespace before it.
//! A line that has only such a tag does not appear in the output. A tag without
//! the `-` leaves an empty line, which separates two declarations.

use std::io;

use askama::Template;
use facet_generate::generation::indent::{self, IndentConfig, IndentWrite, IndentedWriter};

/// One level of indentation in a template.
const LEVEL: &str = "    ";

/// Renders `template` and writes it to `w`, at the current level of `w`.
///
/// The output always ends with a newline.
pub fn write_template(w: &mut dyn IndentWrite, template: &impl Template) -> io::Result<()> {
    for line in template.render()?.lines() {
        write_line(w, line)?;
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
/// recognises their levels. The template writes them in a loop, which puts
/// each line at the level of the loop body.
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

    use super::*;

    #[derive(Template)]
    #[template(
        source = "
class A {
    {%- for line in doc %}
    {{ line }}
    {%- endfor %}
    f() {
        {%- for line in body %}
        {{ line }}
        {%- endfor %}
    }

    g() {}
}
",
        ext = "j2"
    )]
    struct Example {
        doc: Vec<String>,
        body: Vec<String>,
    }

    fn example() -> Example {
        Example {
            doc: fragment(|w| write_doc(w, &["Does `f`.", "", "Ends with */ here."])).unwrap(),
            body: fragment(|w| {
                write!(w, "if (x) ")?;
                indent::block(w, |w| writeln!(w, "y();"))
            })
            .unwrap(),
        }
    }

    /// Writes the example one level in, then a line at level 0.
    fn render(config: IndentConfig) -> String {
        let mut buffer = Vec::new();
        let mut w = IndentedWriter::new(&mut buffer, config);
        indent::indent(&mut w, |w| write_template(w, &example())).unwrap();
        writeln!(w, "after").unwrap();
        String::from_utf8(buffer).unwrap()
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
        assert_eq!(render(IndentConfig::Space(2)), expected.replace('>', "  "));
        assert_eq!(render(IndentConfig::Tab), expected.replace('>', "\t"));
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
        assert!(write_template(&mut w, &example()).is_err());
        assert_eq!(w.level, 0);
    }
}
