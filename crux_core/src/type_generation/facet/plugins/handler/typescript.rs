//! TypeScript: `EffectSink`, the `EffectHandler` interface and
//! `EffectDispatcher`.

use std::io;

use askama::Template;
use facet_generate::generation::{
    CodeGeneratorConfig,
    bincode::typescript::write_serialize_value,
    indent::IndentWrite,
    typescript::{render_type, write_doc},
};

use super::{
    super::{
        Variant, lower_camel,
        template::{fragment, write_template},
    },
    Matched,
};

#[derive(Template)]
#[template(path = "handler/typescript.j2")]
struct HandlerTemplate<'a> {
    effect: &'a str,
    methods: Vec<Method<'a>>,
}

/// A method of `EffectHandler`, and the `switch` case that calls it.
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
    shape: Shape,
}

/// The signature of a handler method, and how the dispatcher resolves the
/// request.
enum Shape {
    /// The operation declares no kind, so the method gets a `resolve` callback.
    Legacy,
    Stream {
        /// The TypeScript type of an item.
        item: String,
        /// The lines that serialize the variable `item`.
        serialize_item: Vec<String>,
    },
    Request {
        /// The TypeScript type of the output.
        output: String,
        /// The lines that serialize the variable `output`.
        serialize_output: Vec<String>,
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
        &HandlerTemplate {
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
            item: render_output(variant, config),
            serialize_item: serialize("item", variant, config)?,
        }
    } else if variant.is_request() {
        Shape::Request {
            output: render_output(variant, config),
            serialize_output: serialize("output", variant, config)?,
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
