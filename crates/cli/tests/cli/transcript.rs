use serde_json::{Value, json};

/// The words and sentences of get_transcript by name; an agent reads a word as `i start_us-end_us?p text (pause N)` on
/// a line of its own and a sentence as `from-to start_us-end_us text`.
pub fn by_name(tool: &str, mut result: Value) -> Value {
    if tool != "get_transcript" {
        return result;
    }
    let strings = |field: &Value| -> Vec<String> {
        field.as_array().into_iter().flatten().map(|s| s.as_str().unwrap().to_owned()).collect()
    };
    let numbers = |pair: &str| -> [i64; 2] {
        let (a, b) = pair.split_once('-').unwrap();
        [a.parse().unwrap(), b.parse().unwrap()]
    };
    if result.get("words").is_some() {
        let sentences = strings(&result["words"]);
        let word = |line: &str| {
            let mut parts = line.splitn(3, ' ');
            let i: usize = parts.next().unwrap().parse().unwrap();
            let (span, p) = parts.next().map(|at| at.split_once('?').unwrap_or((at, ""))).unwrap();
            let ([start, end], said) = (numbers(span), parts.next().unwrap());
            let text = said.split_once(" (pause ").map_or(said, |(text, _)| text);
            json!({"i": i, "start_us": start, "end_us": end, "text": text, "p": p.parse::<f64>().ok()})
        };
        result["words"] = sentences.iter().flat_map(|s| s.lines()).map(word).collect();
    }
    if result.get("sentences").is_some() {
        let sentence = |line: &String| {
            let mut parts = line.splitn(3, ' ');
            let ([from, to], [start, end]) = (numbers(parts.next().unwrap()), numbers(parts.next().unwrap()));
            json!({"from": from, "to": to, "start_us": start, "end_us": end, "text": parts.next().unwrap()})
        };
        result["sentences"] = strings(&result["sentences"]).iter().map(sentence).collect();
    }
    result
}
