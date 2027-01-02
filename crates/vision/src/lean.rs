//! Models in less memory: the subject model with the same result, its two hungriest steps taken in parts and added up,
//! which is what they compute anyway, and the voice separation model for a shorter sound. Works on the ONNX file's bytes,
//! so the model that is downloaded stays as it is.

/// A field of a protobuf message: its number, its bytes with the tag and its content.
struct Field<'a> {
    number: u64,
    whole: &'a [u8],
    body: &'a [u8],
}

fn varint(bytes: &[u8], at: &mut usize) -> Option<u64> {
    let mut value = 0;
    for shift in (0..64).step_by(7) {
        let byte = *bytes.get(*at)?;
        *at += 1;
        value |= u64::from(byte & 0x7f) << shift;
        if byte < 0x80 {
            return Some(value);
        }
    }
    None
}

fn fields(bytes: &[u8]) -> Option<Vec<Field<'_>>> {
    let (mut at, mut out) = (0, Vec::new());
    while at < bytes.len() {
        let start = at;
        let tag = varint(bytes, &mut at)?;
        let from = match tag & 7 {
            0 => {
                let from = at;
                varint(bytes, &mut at)?;
                from
            }
            2 => {
                let length = usize::try_from(varint(bytes, &mut at)?).ok()?;
                at = at.checked_add(length)?;
                at - length
            }
            _ => return None,
        };
        out.push(Field { number: tag >> 3, whole: bytes.get(start..at)?, body: bytes.get(from..at)? });
    }
    Some(out)
}

pub(crate) fn put_varint(out: &mut Vec<u8>, mut value: u64) {
    while value >= 0x80 {
        out.push(value as u8 | 0x80);
        value >>= 7;
    }
    out.push(value as u8);
}

pub(crate) fn put(out: &mut Vec<u8>, number: u64, body: &[u8]) {
    put_varint(out, number << 3 | 2);
    put_varint(out, body.len() as u64);
    out.extend_from_slice(body);
}

const GRAPH: u64 = 7;
const NODE: u64 = 1;
const INITIALIZER: u64 = 5;
const INPUT: u64 = 11;
const OUTPUT: u64 = 12;
const FLOAT: u8 = 1;

struct Node<'a> {
    inputs: Vec<&'a str>,
    output: &'a str,
    name: &'a str,
    kind: &'a str,
    attributes: Vec<&'a [u8]>,
}

impl<'a> Node<'a> {
    fn read(body: &'a [u8]) -> Option<Self> {
        let mut node = Node { inputs: Vec::new(), output: "", name: "", kind: "", attributes: Vec::new() };
        for field in fields(body)? {
            let text = || std::str::from_utf8(field.body).ok();
            match field.number {
                1 => node.inputs.push(text()?),
                2 if node.output.is_empty() => node.output = text()?,
                3 => node.name = text()?,
                4 => node.kind = text()?,
                5 => node.attributes.push(field.whole),
                _ => {}
            }
        }
        Some(node)
    }
}

/// The parts of the graph that take the place of what is left out.
#[derive(Default)]
struct Added(Vec<u8>);

impl Added {
    fn node(&mut self, kind: &str, inputs: &[&str], output: &str, attributes: &[&[u8]]) {
        let mut body = Vec::new();
        inputs.iter().for_each(|input| put(&mut body, 1, input.as_bytes()));
        put(&mut body, 2, output.as_bytes());
        put(&mut body, 3, output.as_bytes());
        put(&mut body, 4, kind.as_bytes());
        attributes.iter().for_each(|attribute| body.extend_from_slice(attribute));
        put(&mut self.0, NODE, &body);
    }

    fn tensor(&mut self, name: &str, dims: &[i64], kind: u8, raw: &[u8]) {
        let mut body = Vec::new();
        for &dim in dims {
            body.push(1 << 3);
            put_varint(&mut body, dim as u64);
        }
        body.extend_from_slice(&[2 << 3, kind]);
        put(&mut body, 8, name.as_bytes());
        put(&mut body, 9, raw);
        put(&mut self.0, INITIALIZER, &body);
    }

    fn table(&mut self, name: &str, dims: &[i64], values: &[i64]) {
        const INT64: u8 = 7;
        self.tensor(name, dims, INT64, &values.iter().flat_map(|v| v.to_le_bytes()).collect::<Vec<_>>());
    }

    fn numbers(&mut self, name: &str, values: &[i64]) {
        self.table(name, &[values.len() as i64], values);
    }

    fn zeros(&mut self, name: &str, dims: &[i64]) {
        self.tensor(name, dims, FLOAT, &vec![0; dims.iter().product::<i64>() as usize * 4]);
    }

    /// The channels `from..to` of `input`, its second dimension.
    fn channels(&mut self, input: &str, from: i64, to: i64, output: &str) {
        let [start, end, axis] = ["start", "end", "axis"].map(|part| format!("{output}/{part}"));
        self.numbers(&start, &[from]);
        self.numbers(&end, &[to]);
        self.numbers(&axis, &[1]);
        self.node("Slice", &[input, &start, &end, &axis], output, &[]);
    }
}

/// How many parts a deformable convolution over 7 × 7 points is taken in: each needs room for every point it reads.
const PARTS: i64 = 8;

/// The model in `bytes` changed so, or none when it is not built as expected.
pub fn lean(bytes: &[u8], side: usize) -> Option<Vec<u8>> {
    let model = fields(bytes)?;
    let graph = fields(model.iter().find(|f| f.number == GRAPH)?.body)?;
    let mut nodes = Vec::new();
    let mut shapes = std::collections::HashMap::new();
    let mut result = "";
    for (k, field) in graph.iter().enumerate() {
        match field.number {
            NODE => nodes.push((k, Node::read(field.body)?)),
            INITIALIZER => {
                let (mut dims, mut name) = (Vec::new(), "");
                for part in fields(field.body)? {
                    if part.number == 1 {
                        let mut at = 0;
                        while at < part.body.len() {
                            dims.push(varint(part.body, &mut at)? as i64);
                        }
                    } else if part.number == 8 {
                        name = std::str::from_utf8(part.body).ok()?;
                    }
                }
                shapes.insert(name, dims);
            }
            OUTPUT => result = std::str::from_utf8(fields(field.body)?.iter().find(|f| f.number == 1)?.body).ok()?,
            _ => {}
        }
    }
    let making = |output: &str| nodes.iter().find(|(_, node)| node.output == output);
    let mut left_out = std::collections::HashSet::new();
    let mut added = Added::default();

    // The last step weighs 120 full-size layers into one: the 96 enlarged ones are weighed before they are enlarged.
    let (last_at, last) = making(result)?;
    let (join_at, join) = making(last.inputs.first()?)?;
    let (enlarge_at, enlarge) = making(join.inputs.first()?)?;
    if [last.kind, join.kind, enlarge.kind] != ["Conv", "Concat", "Resize"] || last.inputs.len() != 3 {
        return None;
    }
    let layers = shapes.get(last.inputs[1])?.get(1).copied()?;
    let own = shapes.get(making(join.inputs.get(1)?)?.1.inputs.get(1)?)?.first().copied()?;
    let attributes = &last.attributes;
    added.channels(last.inputs[1], 0, layers - own, "lean/enlarged/weight");
    added.node("Conv", &[enlarge.inputs[0], "lean/enlarged/weight", last.inputs[2]], "lean/small", attributes);
    added.numbers("lean/size", &[1, 1, side as i64, side as i64]);
    added.node("Resize", &["lean/small", "", "", "lean/size"], "lean/enlarged", &enlarge.attributes);
    added.channels(last.inputs[1], layers - own, layers, "lean/own/weight");
    added.node("Conv", &[join.inputs[1], "lean/own/weight"], "lean/own", attributes);
    added.node("Add", &["lean/own", "lean/enlarged"], result, &[]);
    left_out.extend([*last_at, *join_at, *enlarge_at]);

    for (k, node) in nodes.iter().filter(|(_, node)| node.kind == "DeformConv") {
        let shape = shapes.get(node.inputs.get(1)?)?;
        if shape.get(2) != Some(&7) || shape[1] % PARTS != 0 {
            continue;
        }
        let step = shape[1] / PARTS;
        let mut sum = String::new();
        for part in 0..PARTS {
            let output = format!("{}/{part}", node.name);
            let [layers, weight] = ["layers", "weight"].map(|what| format!("{output}/{what}"));
            added.channels(node.inputs[0], part * step, (part + 1) * step, &layers);
            added.channels(node.inputs[1], part * step, (part + 1) * step, &weight);
            let mut inputs = node.inputs.clone();
            (inputs[0], inputs[1]) = (&layers, &weight);
            added.node("DeformConv", &inputs, &output, &node.attributes);
            if part == 0 {
                sum = output;
                continue;
            }
            let next = if part == PARTS - 1 { node.output.to_owned() } else { format!("{output}/sum") };
            added.node("Add", &[&sum, &output], &next, &[]);
            sum = next;
        }
        left_out.insert(*k);
    }

    let mut changed = Vec::with_capacity(bytes.len() + added.0.len());
    for (k, field) in graph.iter().enumerate() {
        if !left_out.contains(&k) {
            changed.extend_from_slice(field.whole);
        }
    }
    changed.extend_from_slice(&added.0);
    let mut out = Vec::with_capacity(changed.len() + 1024);
    for field in &model {
        if field.number == GRAPH { put(&mut out, GRAPH, &changed) } else { out.extend_from_slice(field.whole) }
    }
    Some(out)
}

/// Frames the voice separation model hears in `windows` of its windows of 64, whose last one is 52 short.
pub const fn frames_in(windows: usize) -> usize {
    windows * 64 - 52
}

/// How many windows the voice separation model is built for.
const WINDOWS: i64 = 18;
/// It looks at the sound coarser in time in two steps, each taken in parts of 32 frames.
const PART: i64 = 32;

fn numbers_in(raw: &[u8]) -> Vec<i64> {
    raw.as_chunks::<8>().0.iter().map(|bytes| i64::from_le_bytes(*bytes)).collect()
}

/// The voice separation model in `bytes` for a sound of `windows` windows instead of 18, or none when it is not built as
/// expected. Its weights, in a file of their own, hold for any length; only the sizes written into the graph change.
pub fn shorter(bytes: &[u8], windows: usize) -> Option<Vec<u8>> {
    let model = fields(bytes)?;
    let graph = fields(model.iter().find(|f| f.number == GRAPH)?.body)?;
    let windows = i64::try_from(windows).ok().filter(|windows| (4..=WINDOWS).contains(windows))?;
    let frames = windows * 64 - 52;
    let (half, quarter) = (frames / 2, frames / 4);
    let part = quarter / 9;
    let sized = |value: i64| match value {
        1100 => frames,
        14_300 => 13 * frames,
        1152 => 64 * windows,
        550 => half,
        275 => quarter,
        other => other,
    };
    let split = |value: i64| match value {
        256 => 8 * part,
        PART => part,
        19 => quarter - 8 * part,
        38 => half - 16 * part,
        6 => half - 17 * part,
        other => other,
    };

    let mut added = Added::default();
    let mut left_out = std::collections::HashSet::new();
    let (mut by_window, mut ends) = (Vec::new(), Vec::new());
    for (k, field) in graph.iter().enumerate().filter(|(_, field)| field.number == INITIALIZER) {
        let (mut dims, mut name, mut raw) = (Vec::new(), "", None);
        for part in fields(field.body)? {
            match part.number {
                1 => {
                    let mut at = 0;
                    while at < part.body.len() {
                        dims.push(varint(part.body, &mut at)? as i64);
                    }
                }
                8 => name = std::str::from_utf8(part.body).ok()?,
                9 => raw = Some(part.body),
                _ => {}
            }
        }
        if name.starts_with("zero_columns_") {
            let [groups, heads, rows, columns] = dims[..] else { return None };
            added.zeros(name, &[groups, heads, split(rows), columns]);
        } else if name.ends_with("/positions") {
            let [rows, length] = dims[..] else { return None };
            let (rows, length) = (sized(rows), sized(length));
            added.table(name, &[rows, length], &(0..rows).flat_map(|_| 0..length).collect::<Vec<_>>());
        } else if let Some(raw) = raw
            && dims.len() == 1
            && raw.len() as i64 == dims[0] * 8
        {
            let values = numbers_in(raw);
            if values == [WINDOWS] {
                ends.push(name);
            }
            let changed: Vec<i64> = match values[..] {
                [a, b, count, 64, 64] if count == WINDOWS || count == WINDOWS + 1 => {
                    if count > WINDOWS {
                        by_window.push(name);
                    }
                    vec![a, b, count - WINDOWS + windows, 64, 64]
                }
                _ if name.ends_with("/sizes") => values.iter().map(|&value| split(value)).collect(),
                _ => values.iter().map(|&value| sized(value)).collect(),
            };
            if changed == values {
                continue;
            }
            added.numbers(name, &changed);
        } else {
            continue;
        }
        left_out.insert(k);
    }

    let mut nodes = Vec::new();
    for (k, field) in graph.iter().enumerate().filter(|(_, field)| field.number == NODE) {
        nodes.push((k, Node::read(field.body)?));
    }
    added.numbers("short/windows", &[windows]);
    // The last two windows know where the sound ends, the others do not differ past the first.
    added.numbers("short/kept", &(0..windows - 2).chain([WINDOWS - 2, WINDOWS - 1]).collect::<Vec<_>>());
    let in_windows: std::collections::HashSet<&str> = nodes
        .iter()
        .filter(|(_, node)| node.kind == "Reshape" && node.inputs.get(1).is_some_and(|shape| by_window.contains(shape)))
        .map(|(_, node)| node.output)
        .collect();
    let mut biases = std::collections::HashSet::new();
    for (k, node) in &nodes {
        if node.kind == "Slice" && in_windows.contains(node.inputs[0]) && ends.contains(&node.inputs[2]) {
            let mut inputs = node.inputs.clone();
            inputs[2] = "short/windows";
            added.node("Slice", &inputs, node.output, &node.attributes);
        } else if node.kind == "Add" && node.inputs[1].ends_with(".window_bias_1100") {
            let bias = format!("short/{}", node.inputs[1]);
            if biases.insert(node.inputs[1]) {
                added.node("Gather", &[node.inputs[1], "short/kept"], &bias, &[]);
            }
            added.node("Add", &[node.inputs[0], &bias], node.output, &node.attributes);
        } else {
            continue;
        }
        left_out.insert(*k);
    }
    if biases.is_empty() {
        return None;
    }

    let mut changed = Vec::with_capacity(bytes.len() + added.0.len());
    for (k, field) in graph.iter().enumerate() {
        if field.number == INPUT || field.number == OUTPUT {
            let name = fields(field.body)?.iter().find(|f| f.number == 1)?.body;
            put(&mut changed, field.number, &value(name, &[1, 2050, frames, 2]));
        } else if !left_out.contains(&k) {
            changed.extend_from_slice(field.whole);
        }
    }
    changed.extend_from_slice(&added.0);
    let mut out = Vec::with_capacity(changed.len() + 1024);
    for field in &model {
        if field.number == GRAPH { put(&mut out, GRAPH, &changed) } else { out.extend_from_slice(field.whole) }
    }
    Some(out)
}

/// The model in `bytes` with its inputs at the sizes `inputs` gives and the input `fixed` always that number, so every
/// size in it is known before it runs, which the graphics chip needs; none when it lacks one of them.
pub fn sized(bytes: &[u8], inputs: &[(&str, Vec<i64>)], fixed: (&str, f32)) -> Option<Vec<u8>> {
    let model = fields(bytes)?;
    let graph = fields(model.iter().find(|f| f.number == GRAPH)?.body)?;
    let (mut changed, mut found) = (Vec::with_capacity(bytes.len() + 1024), 0);
    for field in &graph {
        if field.number != INPUT {
            changed.extend_from_slice(field.whole);
            continue;
        }
        let name = std::str::from_utf8(fields(field.body)?.iter().find(|f| f.number == 1)?.body).ok()?;
        found += 1;
        if name != fixed.0 {
            let (_, dims) = inputs.iter().find(|(input, _)| *input == name)?;
            put(&mut changed, INPUT, &value(name.as_bytes(), dims));
        }
    }
    if found != inputs.len() + 1 {
        return None;
    }
    let mut number = Added::default();
    number.tensor(fixed.0, &[1], FLOAT, &fixed.1.to_le_bytes());
    changed.extend_from_slice(&number.0);
    let mut out = Vec::with_capacity(changed.len() + 1024);
    for field in &model {
        if field.number == GRAPH { put(&mut out, GRAPH, &changed) } else { out.extend_from_slice(field.whole) }
    }
    Some(out)
}

/// What a graph says of an input or output of 32-bit numbers.
fn value(name: &[u8], dims: &[i64]) -> Vec<u8> {
    let mut shape = Vec::new();
    for &dim in dims {
        let mut body = vec![1 << 3];
        put_varint(&mut body, dim as u64);
        put(&mut shape, 1, &body);
    }
    let mut tensor = vec![1 << 3, FLOAT];
    put(&mut tensor, 2, &shape);
    let mut kind = Vec::new();
    put(&mut kind, 1, &tensor);
    let mut out = Vec::new();
    put(&mut out, 1, name);
    put(&mut out, 2, &kind);
    out
}
