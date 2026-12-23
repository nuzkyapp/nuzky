//! The subject model with the same result in less memory: its two hungriest steps, taken in parts and added up, which
//! is what they compute anyway. Works on the ONNX file's bytes, so the model that is downloaded stays as it is.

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
            1 => {
                at += 8;
                at - 8
            }
            2 => {
                let length = usize::try_from(varint(bytes, &mut at)?).ok()?;
                at = at.checked_add(length)?;
                at - length
            }
            5 => {
                at += 4;
                at - 4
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
const OUTPUT: u64 = 12;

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

    fn numbers(&mut self, name: &str, values: &[i64]) {
        const INT64: u8 = 7;
        let mut body = vec![1 << 3];
        put_varint(&mut body, values.len() as u64);
        body.extend_from_slice(&[2 << 3, INT64]);
        put(&mut body, 8, name.as_bytes());
        put(&mut body, 9, &values.iter().flat_map(|v| v.to_le_bytes()).collect::<Vec<_>>());
        put(&mut self.0, INITIALIZER, &body);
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
