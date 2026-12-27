use std::error::Error;
use std::fmt::{self, Debug, Write};

use naga::valid::{Capabilities, ModuleInfo, ValidationFlags, Validator};
use naga::{Expression, Statement, TypeInner};
use serde::Serialize;

use crate::{Bytes, answer, text, with_stack};

/// What a level of nesting may take, each at least a byte of the text.
const STACK_PER_BYTE: usize = 4096;

#[derive(Serialize)]
struct Answer {
    refused: Option<Refused>,
    module: Option<Module>,
}

#[derive(Serialize)]
struct Span {
    start: usize,
    end: usize,
}

/// `messages` are an error and what caused it, outermost first.
#[derive(Serialize)]
struct Refused {
    messages: Vec<String>,
    spans: Vec<Option<Span>>,
}

#[derive(Serialize)]
struct Module {
    types: Vec<Type>,
    constants: Vec<Named>,
    overrides: Vec<Named>,
    globals: Vec<Global>,
    functions: Vec<Function>,
    entry_points: Vec<String>,
    invalid: Option<Refused>,
}

#[derive(Serialize)]
struct Named {
    name: Option<String>,
    span: Option<Span>,
}

#[derive(Serialize)]
struct Type {
    name: Option<String>,
    span: Option<Span>,
    kind: String,
    size: Option<u32>,
    vector: Option<Vector>,
}

#[derive(Serialize)]
struct Vector {
    size: u8,
    scalar: String,
    width: u8,
}

#[derive(Serialize)]
struct Global {
    name: Option<String>,
    span: Option<Span>,
    space: String,
    ty: usize,
}

#[derive(Serialize)]
struct Function {
    name: Option<String>,
    span: Option<Span>,
    arguments: Vec<usize>,
    result: Option<usize>,
    locals: Vec<usize>,
    expressions: Vec<Node>,
    statements: Vec<Step>,
}

#[derive(Serialize)]
struct Node {
    kind: String,
    span: Option<Span>,
    #[serde(skip_serializing_if = "Option::is_none")]
    global: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    size: Option<u32>,
}

#[derive(Serialize)]
struct Step {
    kind: String,
    span: Option<Span>,
    #[serde(skip_serializing_if = "Option::is_none")]
    calls: Option<usize>,
}

/// The name of an enum's variant, as `Debug` starts with it.
fn variant(value: &impl Debug) -> String {
    struct Name(String);
    impl Write for Name {
        fn write_str(&mut self, text: &str) -> fmt::Result {
            let end = text.find(|c: char| !c.is_alphanumeric()).unwrap_or(text.len());
            self.0.push_str(&text[..end]);
            if end == text.len() { Ok(()) } else { Err(fmt::Error) }
        }
    }
    let mut name = Name(String::new());
    let _ = write!(name, "{value:?}");
    name.0
}

fn place(span: naga::Span) -> Option<Span> {
    span.to_range().map(|range| Span { start: range.start, end: range.end })
}

fn messages(error: &dyn Error) -> Vec<String> {
    std::iter::successors(Some(error), |&error| error.source()).map(ToString::to_string).collect()
}

fn statements(block: &naga::Block, out: &mut Vec<Step>) {
    for (statement, span) in block.span_iter() {
        let calls = match statement {
            Statement::Call { function, .. } => Some(function.index()),
            _ => None,
        };
        out.push(Step { kind: variant(statement), span: place(*span), calls });
        match statement {
            Statement::Block(inner) => statements(inner, out),
            Statement::If { accept, reject, .. } => {
                statements(accept, out);
                statements(reject, out);
            }
            Statement::Switch { cases, .. } => cases.iter().for_each(|case| statements(&case.body, out)),
            Statement::Loop { body, continuing, .. } => {
                statements(body, out);
                statements(continuing, out);
            }
            _ => {}
        }
    }
}

fn described(module: &naga::Module, valid: Result<&ModuleInfo, Refused>) -> Module {
    let ctx = module.to_ctx();
    let info = valid.as_ref().ok().copied();
    let functions = module.functions.iter().map(|(h, function)| {
        let mut body = Vec::new();
        statements(&function.body, &mut body);
        let expressions = function.expressions.iter().map(|(e, expression)| Node {
            kind: variant(expression),
            span: place(function.expressions.get_span(e)),
            global: match expression {
                Expression::GlobalVariable(global) => Some(global.index()),
                _ => None,
            },
            size: info.and_then(|info| info[h][e].ty.inner_with(&module.types).try_size(ctx)),
        });
        Function {
            name: function.name.clone(),
            span: place(module.functions.get_span(h)),
            arguments: function.arguments.iter().map(|argument| argument.ty.index()).collect(),
            result: function.result.as_ref().map(|result| result.ty.index()),
            locals: function.local_variables.iter().map(|(_, local)| local.ty.index()).collect(),
            expressions: expressions.collect(),
            statements: body,
        }
    });
    let types = module.types.iter().map(|(h, ty)| Type {
        name: ty.name.clone(),
        span: place(module.types.get_span(h)),
        kind: variant(&ty.inner),
        size: ty.inner.try_size(ctx),
        vector: match ty.inner {
            TypeInner::Vector { size, scalar } => {
                Some(Vector { size: size as u8, scalar: variant(&scalar.kind), width: scalar.width })
            }
            _ => None,
        },
    });
    let globals = module.global_variables.iter().map(|(h, global)| Global {
        name: global.name.clone(),
        span: place(module.global_variables.get_span(h)),
        space: variant(&global.space),
        ty: global.ty.index(),
    });
    let constants =
        module.constants.iter().map(|(h, c)| Named { name: c.name.clone(), span: place(module.constants.get_span(h)) });
    let overrides =
        module.overrides.iter().map(|(h, o)| Named { name: o.name.clone(), span: place(module.overrides.get_span(h)) });
    Module {
        types: types.collect(),
        constants: constants.collect(),
        overrides: overrides.collect(),
        globals: globals.collect(),
        functions: functions.collect(),
        entry_points: module.entry_points.iter().map(|entry| entry.name.clone()).collect(),
        invalid: valid.err(),
    }
}

fn read(source: &str, capabilities: Capabilities) -> Answer {
    let module = match naga::front::wgsl::parse_str(source) {
        Ok(module) => module,
        Err(e) => {
            let spans = e.labels().map(|(span, _)| place(span)).collect();
            return Answer { refused: Some(Refused { messages: vec![e.message().to_owned()], spans }), module: None };
        }
    };
    let valid = Validator::new(ValidationFlags::all(), capabilities).validate(&module).map_err(|e| Refused {
        messages: messages(e.as_inner()),
        spans: e.spans().map(|(span, _)| place(*span)).collect(),
    });
    let module = match valid {
        Ok(info) => described(&module, Ok(&info)),
        Err(refused) => described(&module, Err(refused)),
    };
    Answer { refused: None, module: Some(module) }
}

/// What naga reads in a WGSL text, as JSON: `refused` when it does not parse, else `module` with everything it declares,
/// `invalid` when it does not validate, and the size of every expression when it does. Types, globals and functions are
/// named by their place in their list, and a function comes after those it calls. Statements stand in the order of the
/// text, each before those in it. Spans are bytes of the text, null where naga has none, and a size is null when it is
/// too large to count. `everything` validates with every capability, else with none.
///
/// # Safety
/// `source` points to `len` bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nzf_wgsl(source: *const u8, len: usize, everything: bool) -> *mut Bytes {
    answer(|| {
        let capabilities = if everything { Capabilities::all() } else { Capabilities::empty() };
        let source = unsafe { text(source, len) };
        with_stack((1 << 20) + source.len() * STACK_PER_BYTE, || {
            serde_json::to_vec(&read(&source, capabilities)).expect("the answer is plain data")
        })
    })
}
