//! TypeScript: `EffectSink`, the `EffectHandler` interface and
//! `EffectDispatcher`.

use std::io;

use facet_generate::generation::{
    CodeGeneratorConfig,
    bincode::typescript::write_serialize_value,
    indent::IndentWrite,
    typescript::{render_type, write_doc},
};
use serde::Serialize;

use super::{
    super::{
        Variant, lower_camel,
        template::{fragment, write_template},
    },
    Matched,
};

#[derive(Serialize)]
struct Context<'a> {
    effect: &'a str,
    methods: Vec<Method<'a>>,
}

/// A method of `EffectHandler`, and the `switch` case that calls it.
#[derive(Serialize)]
struct Method<'a> {
    name: String,
    /// The name of the effect variant that the method handles.
    variant: &'a str,
    /// The TypeScript type of the operation.
    operation: String,
    /// The lines of the doc comment of the operation. `Core` handles the render
    /// operation, and the template has a doc for that method, so there the
    /// list is empty.
    doc: Vec<String>,
    #[serde(flatten)]
    shape: Shape,
}

/// The signature of a handler method, and how the dispatcher resolves the
/// request. The template reads the name of the variant as `method.shape`, for
/// example `"request"`, and the fields as fields of `method`.
#[derive(Serialize)]
#[serde(tag = "shape", rename_all = "lowercase")]
enum Shape {
    /// The operation declares no kind, so the method gets a `resolve` callback.
    Legacy,
    Stream {
        /// The TypeScript type of an item of the stream.
        output: String,
        /// The lines that serialize the variable `item`.
        serialize: Vec<String>,
    },
    Request {
        /// The TypeScript type of the output.
        output: String,
        /// The lines that serialize the variable `output`.
        serialize: Vec<String>,
    },
    /// The method is optional, because `Core` handles the operation.
    Render,
    Notify,
}

pub(super) fn emit(
    w: &mut dyn IndentWrite,
    m: &Matched<'_>,
    config: &CodeGeneratorConfig,
) -> io::Result<()> {
    let methods = m
        .variants
        .iter()
        .map(|variant| method(variant, config))
        .collect::<io::Result<_>>()?;
    write_template(
        w,
        "handler/typescript.j2",
        include_str!("typescript.j2"),
        &Context {
            effect: m.name,
            methods,
        },
    )
}

fn method<'a>(variant: &Variant<'a>, config: &CodeGeneratorConfig) -> io::Result<Method<'a>> {
    let doc = if variant.render {
        vec![]
    } else {
        fragment(|w| write_doc(w, variant.doc))?
    };
    let shape = if variant.is_legacy() {
        Shape::Legacy
    } else if variant.is_stream() {
        Shape::Stream {
            output: render_output(variant, config),
            serialize: serialize("item", variant, config)?,
        }
    } else if variant.is_request() {
        Shape::Request {
            output: render_output(variant, config),
            serialize: serialize("output", variant, config)?,
        }
    } else if variant.render {
        Shape::Render
    } else {
        Shape::Notify
    };
    Ok(Method {
        name: lower_camel(variant.name),
        variant: variant.name,
        operation: render_type(variant.operation, config),
        doc,
        shape,
    })
}

/// The lines that serialize the variable `value`, which holds the output of
/// `variant`.
fn serialize(
    value: &str,
    variant: &Variant<'_>,
    config: &CodeGeneratorConfig,
) -> io::Result<Vec<String>> {
    variant.output.as_ref().map_or_else(
        || Ok(vec![]),
        |output| fragment(|w| write_serialize_value(w, value, output, config)),
    )
}

fn render_output(variant: &Variant<'_>, config: &CodeGeneratorConfig) -> String {
    variant
        .output
        .as_ref()
        .map_or_else(|| "void".to_string(), |format| render_type(format, config))
}

#[cfg(test)]
mod tests {
    use facet_generate::generation::indent::{IndentConfig, IndentedWriter};
    use minijinja::context;

    use super::*;

    const TEMPLATE: &str = include_str!("typescript.j2");

    fn render(source: &str, context: &impl Serialize) -> io::Result<String> {
        let mut buffer = Vec::new();
        let mut w = IndentedWriter::new(&mut buffer, IndentConfig::Space(4));
        write_template(&mut w, "handler/typescript.j2", source, context)?;
        Ok(String::from_utf8(buffer).unwrap())
    }

    /// `Core` does not handle a notification other than the render operation,
    /// so its method is not optional.
    #[test]
    fn a_notification_is_a_required_method() {
        let source = render(
            TEMPLATE,
            &Context {
                effect: "Effect",
                methods: vec![Method {
                    name: "log".to_string(),
                    variant: "Log",
                    operation: "LogOperation".to_string(),
                    doc: vec!["/** Log a message. */".to_string()],
                    shape: Shape::Notify,
                }],
            },
        )
        .unwrap();

        let method = "
export interface EffectHandler {
    /** Log a message. */
    log(operation: LogOperation): void;
}
";
        let case = r#"
            case "Log": {
                this.handler.log(effect.value);
                break;
            }
"#;
        assert!(source.contains(method), "no method in:\n{source}");
        assert!(source.contains(case), "no case in:\n{source}");
    }

    /// The interface and the dispatcher each have a branch for every shape.
    /// The two parts are rendered separately, because the first error ends the
    /// output.
    #[test]
    fn an_unknown_shape_is_an_error() {
        let context = context! {
            effect => "Effect",
            methods => [context! {
                name => "log",
                variant => "Log",
                operation => "LogOperation",
                doc => Vec::<String>::new(),
                shape => "other",
            }],
        };
        let parts: Vec<_> = TEMPLATE.split("export class EffectDispatcher").collect();
        assert_eq!(parts.len(), 2);
        for part in parts {
            let error = render(part, &context).unwrap_err().to_string();
            assert!(
                error.starts_with(
                    "invalid operation: unknown shape: other (in handler/typescript.j2:"
                ),
                "{error}"
            );
        }
    }
}
