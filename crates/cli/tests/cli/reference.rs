//! `docs/MCP.md` and `docs/CLI.md` are generated from what an agent and a terminal get: the tools as MCP lists them,
//! the rules that decide which calls only read, and the help the program prints. What none of those say (what a call
//! answers, what can go wrong, an example that was run) comes from `docs/reference/mcp.json` and
//! `docs/reference/cli.json`. The test fails while a page is out of date.

use std::collections::BTreeSet;
use std::fmt::Write;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde::Deserialize;
use serde_json::{Map, Value, json};

const WRITE: &str = "NUZKY_WRITE_REFERENCE=1 cargo test --workspace --locked --test cli reference";
const LINE: usize = 100;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct McpNotes {
    groups: Vec<Group<ToolNote>>,
    errors: Map<String, Value>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CliNotes {
    groups: Vec<Group<CommandNote>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Group<T> {
    title: String,
    #[serde(default)]
    about: String,
    entries: Vec<T>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ToolNote {
    name: String,
    summary: String,
    #[serde(default)]
    changes: Vec<Changes>,
    #[serde(default)]
    unstable: String,
    output: String,
    #[serde(default)]
    errors: Vec<String>,
    arguments: Map<String, Value>,
    result: Value,
}

#[derive(Clone, Copy, Deserialize, PartialEq)]
#[serde(rename_all = "lowercase")]
enum Changes {
    Project,
    Files,
    Nuzky,
}

impl Changes {
    const ALL: [Self; 3] = [Self::Project, Self::Files, Self::Nuzky];

    fn words(self) -> &'static str {
        match self {
            Self::Project => "changes the project",
            Self::Files => "writes new files",
            Self::Nuzky => "changes Nuzky's own data on this computer",
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CommandNote {
    name: String,
    summary: String,
    writes: String,
    #[serde(default)]
    unstable: String,
    output: String,
    errors: String,
    example: String,
    result: String,
}

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn notes<T: serde::de::DeserializeOwned>(file: &str) -> T {
    let text = std::fs::read_to_string(root().join(file)).unwrap();
    serde_json::from_str(&text).unwrap_or_else(|error| panic!("{file} is not as the reference needs it: {error}"))
}

fn compact(value: &Value, indent: usize) -> String {
    let one_line = match value {
        Value::Array(items) => {
            format!("[{}]", items.iter().map(|item| compact(item, 0)).collect::<Vec<_>>().join(", "))
        }
        Value::Object(fields) => format!(
            "{{{}}}",
            fields
                .iter()
                .map(|(key, field)| format!("{}: {}", json!(key), compact(field, 0)))
                .collect::<Vec<_>>()
                .join(", ")
        ),
        value => value.to_string(),
    };
    if indent + one_line.chars().count() <= LINE && !one_line.contains('\n') {
        return one_line;
    }
    let (inner, outer) = (" ".repeat(indent + 2), " ".repeat(indent));
    let lines = |lines: Vec<String>| lines.iter().map(|line| format!("{inner}{line}")).collect::<Vec<_>>().join(",\n");
    match value {
        Value::Array(items) => {
            format!("[\n{}\n{outer}]", lines(items.iter().map(|item| compact(item, indent + 2)).collect()))
        }
        Value::Object(fields) => format!(
            "{{\n{}\n{outer}}}",
            lines(
                fields.iter().map(|(key, field)| format!("{}: {}", json!(key), compact(field, indent + 2))).collect()
            )
        ),
        _ => one_line,
    }
}

fn plain(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('*', "\\*")
}

fn kind(schema: &Value) -> String {
    if let Some(values) = schema["enum"].as_array() {
        let values: Vec<_> = values.iter().filter(|value| !value.is_null()).map(|value| format!("`{value}`")).collect();
        return format!("one of {}", values.join(", "));
    }
    let kinds: Vec<&str> = match &schema["type"] {
        Value::String(kind) => vec![kind],
        Value::Array(kinds) => kinds.iter().filter_map(Value::as_str).filter(|kind| *kind != "null").collect(),
        _ => Vec::new(),
    };
    match (kinds.as_slice(), &schema["items"]["type"]) {
        ([], _) => "any JSON".into(),
        (["array"], Value::String(item)) => format!("array of {item}s"),
        (kinds, _) => kinds.join(" or "),
    }
}

fn words_and_types(about: &str) -> (&str, &str) {
    const EDITS: &str = "Some edits no topic names:\n";
    if let Some((words, types)) = about.split_once("Type: ") {
        return (words, types);
    }
    about.find(EDITS).map_or((about, ""), |at| about.split_at(at + EDITS.len()))
}

fn input(schema: &Value) -> String {
    let required: Vec<&str> = schema["required"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
    let mut fields: Vec<(&String, &Value)> = schema["properties"].as_object().into_iter().flatten().collect();
    if fields.is_empty() {
        return "**Input:** none.\n".into();
    }
    fields.sort_by_key(|(name, _)| (!required.contains(&name.as_str()), name.as_str()));
    let mut out = String::from("**Input**\n\n");
    for (name, field) in fields {
        let need = if required.contains(&name.as_str()) { "required" } else { "optional" };
        let (words, types) = words_and_types(field["description"].as_str().unwrap_or_default());
        let mut words = words.split_whitespace().collect::<Vec<_>>().join(" ");
        if let Some(names) = field["items"]["properties"]["type"].get("enum") {
            words = words.replace("Some edits", &format!("The type is {}. Some edits", kind(&json!({"enum": names}))));
        }
        write!(out, "- `{name}` ({}; {need})", kind(field)).unwrap();
        if !words.is_empty() {
            write!(out, ": {}", plain(&words)).unwrap();
        }
        out.push('\n');
        if !types.is_empty() {
            writeln!(out, "\n  ```ts\n  {}\n  ```\n", types.trim_end().replace('\n', "\n  ")).unwrap();
        }
    }
    out.truncate(out.trim_end().len());
    out + "\n"
}

fn codes(text: &str) -> BTreeSet<String> {
    text.split(|c: char| !(c.is_ascii_uppercase() || c == '_'))
        .filter(|word| word.contains('_') && word.split('_').all(|part| part.len() > 1))
        .map(str::to_owned)
        .collect()
}

fn sources() -> String {
    fn read(dir: &Path, all: &mut String) {
        for entry in std::fs::read_dir(dir).unwrap().map(Result::unwrap) {
            let path = entry.path();
            if path.is_dir() {
                read(&path, all);
            } else if path.extension().is_some_and(|extension| extension == "rs") {
                all.push_str(&std::fs::read_to_string(path).unwrap());
            }
        }
    }
    let mut all = String::new();
    for entry in std::fs::read_dir(root().join("crates")).unwrap().map(Result::unwrap) {
        let src = entry.path().join("src");
        if src.is_dir() {
            read(&src, &mut all);
        }
    }
    all
}

fn capitalised(text: &str) -> String {
    text[..1].to_uppercase() + &text[1..]
}

fn access(note: &ToolNote) -> String {
    let does = note.changes.iter().map(|changes| changes.words()).collect::<Vec<_>>().join(" and ");
    match nuzky_mcp::tool_reads(&note.name).unwrap() {
        "always" => "Only reads.".into(),
        "never" => format!("{}.", capitalised(&does)),
        when if does.is_empty() => format!("Only reads, {when}."),
        when => format!("Only reads {when}. Otherwise it {does}."),
    }
}

fn mcp_page(problems: &mut Vec<String>) -> String {
    let notes: McpNotes = notes("docs/reference/mcp.json");
    let tools = nuzky_mcp::tool_list().unwrap();
    let tools = tools.as_array().unwrap();
    let entries: Vec<&ToolNote> = notes.groups.iter().flat_map(|group| &group.entries).collect();
    for tool in tools {
        let name = tool["name"].as_str().unwrap();
        match entries.iter().filter(|note| note.name == name).count() {
            0 => problems.push(format!(
                "docs/reference/mcp.json has no entry for the tool `{name}`. Run it once, then add under the group it belongs to:\n{}",
                compact(
                    &json!({"name": name, "summary": "What it is for, in a sentence or two.", "changes": ["project", "files", "nuzky"],
                        "output": "What it answers.", "errors": [], "arguments": {}, "result": {}}),
                    0
                )
            )),
            1 => {}
            _ => problems.push(format!("docs/reference/mcp.json has two entries for the tool `{name}`.")),
        }
    }
    let mut out = format!(
        "<!-- Generated by crates/cli/tests/cli/reference.rs. Do not edit this page: change the tool or docs/reference/mcp.json, then run\n     {WRITE} -->\n\n\
         # MCP tools\n\n\
         Every tool of Nuzky's MCP server, `nuzky mcp` or `nuzky-app mcp`: {} tools.\n\
         New to this? Start with [Automate Nuzky](AUTOMATION.md), which connects an agent and goes through three whole edits.\n\n\
         The inputs, the access and the full descriptions come from the running program, so they are what an agent gets. \
         Every example was run against the real server. Ids and keys in them are replaced by names in capitals such as `CLIP_ID`, long numbers are \
         rounded and `\"…\"` stands for what was left out. A tool that starts a job answers with its `job_id` at once; its example shows the \
         job once [`job`](#job) says it is done. `session_epoch`, which comes with every answer, is not shown. Neither is `timeline`, which every answer \
         about a project with several timelines has: the id and name of the one it is about.\n\n",
        tools.len()
    );
    out.push_str("## What a tool may touch\n\n| Access | Tools |\n| --- | --- |\n");
    let of = |keep: &dyn Fn(&Value, &ToolNote) -> bool| {
        let named = entries
            .iter()
            .filter(|note| tools.iter().find(|tool| tool["name"] == *note.name).is_some_and(|tool| keep(tool, note)));
        named.map(|note| format!("[`{0}`](#{0})", note.name)).collect::<Vec<_>>().join(", ")
    };
    let reads = |note: &ToolNote| nuzky_mcp::tool_reads(&note.name).unwrap_or_default();
    writeln!(out, "| Only reads | {} |", of(&|_, note| reads(note) == "always")).unwrap();
    writeln!(
        out,
        "| Only reads with some arguments, named at the tool | {} |",
        of(&|_, note| !["always", "never"].contains(&reads(note)))
    )
    .unwrap();
    for changes in Changes::ALL {
        writeln!(out, "| {} | {} |", capitalised(changes.words()), of(&|_, note| note.changes.contains(&changes)))
            .unwrap();
    }
    writeln!(out, "| Uses the internet | {} |", of(&|tool, _| tool["annotations"]["openWorldHint"] == true)).unwrap();
    out.push_str(
        "\nEverything but reading needs a server started with `--allow-write`; without it those calls fail with `READ_ONLY`. \
         A model a tool lacks is downloaded only after the person agreed in the open app; without the app the tool answers `MODEL_MISSING`. \
         The tools \
         that recognise speech, [`transcribe`](#transcribe) and [`measure_template`](#measure_template), download the model that times words without \
         asking. Tools that only read may still keep what they prepared, such as sound or outlines of people, in Nuzky's own folders.\n\n## Contents\n\n",
    );
    for group in &notes.groups {
        let names: Vec<_> = group.entries.iter().map(|note| format!("[`{0}`](#{0})", note.name)).collect();
        writeln!(out, "- **{}:** {}", group.title, names.join(", ")).unwrap();
    }
    out.push_str("- [Errors](#errors)\n\n");
    let sources = sources();
    for group in &notes.groups {
        write!(out, "## {}\n\n", group.title).unwrap();
        if !group.about.is_empty() {
            write!(out, "{}\n\n", group.about).unwrap();
        }
        for note in &group.entries {
            let name = &note.name;
            let Some(tool) = tools.iter().find(|tool| tool["name"] == **name) else {
                problems.push(format!(
                    "docs/reference/mcp.json describes `{name}`, which is no tool any more. Remove its entry."
                ));
                continue;
            };
            let reads = nuzky_mcp::tool_reads(name).unwrap();
            if reads == "always" && !note.changes.is_empty() || reads == "never" && note.changes.is_empty() {
                problems.push(format!(
                    "docs/reference/mcp.json: `changes` of `{name}` does not fit crates/mcp/src/rules.rs, where it reads {reads}."
                ));
            }
            let schema = &tool["inputSchema"];
            for argument in note.arguments.keys().filter(|key| schema["properties"].get(key.as_str()).is_none()) {
                problems.push(format!(
                    "docs/reference/mcp.json: the example of `{name}` passes `{argument}`, which it no longer takes."
                ));
            }
            for needed in schema["required"].as_array().into_iter().flatten().filter_map(Value::as_str) {
                if !note.arguments.contains_key(needed) {
                    problems.push(format!(
                        "docs/reference/mcp.json: the example of `{name}` leaves out `{needed}`, which is required."
                    ));
                }
            }
            let about = tool["description"].as_str().unwrap();
            let mut errors = if name == "get_guide" { BTreeSet::new() } else { codes(about) };
            errors.extend(note.errors.iter().cloned());
            for code in errors.iter().filter(|code| !notes.errors.contains_key(*code)) {
                problems.push(format!(
                    "docs/reference/mcp.json: `{name}` can answer `{code}`, which `errors` does not explain."
                ));
            }
            write!(out, "### {name}\n\n{}\n\n**Access:** {}", note.summary, access(note)).unwrap();
            if tool["annotations"]["openWorldHint"] == true {
                out.push_str(" Uses the internet.");
            }
            out.push_str("\n\n");
            if !note.unstable.is_empty() {
                write!(out, "**Not settled yet:** {}\n\n", note.unstable).unwrap();
            }
            write!(out, "{}\n**Output:** {}\n\n", input(schema), note.output).unwrap();
            if !errors.is_empty() {
                let errors: Vec<_> = errors.iter().map(|code| format!("`{code}`")).collect();
                write!(out, "**Errors:** {}\n\n", errors.join(", ")).unwrap();
            }
            let arguments = compact(&Value::Object(note.arguments.clone()), 0);
            write!(out, "**Example**\n\n```json\n{{\"name\": \"{name}\", \"arguments\": {arguments}}}\n```\n\n")
                .unwrap();
            match &note.result {
                Value::String(words) => write!(out, "{words}\n\n").unwrap(),
                result => write!(out, "```json\n{}\n```\n\n", compact(result, 0)).unwrap(),
            }
            write!(
                out,
                "<details>\n<summary>Full description, as agents read it</summary>\n\n{}\n\n</details>\n\n",
                plain(about)
            )
            .unwrap();
        }
    }
    out.push_str(
        "## Errors\n\nA call that fails answers with `isError: true` and one line, `CODE: what happened`. \
         Read the code, not the words, which change. These are the codes the tools name; a rarer one carries its own words.\n\n\
         | Code | What it means |\n| --- | --- |\n",
    );
    for (code, about) in &notes.errors {
        if !sources.contains(code.as_str()) {
            problems.push(format!(
                "docs/reference/mcp.json explains the error `{code}`, which no Rust code sends any more. Remove it."
            ));
        }
        writeln!(out, "| `{code}` | {} |", about.as_str().unwrap_or_default()).unwrap();
    }
    out
}

fn commands() -> Vec<(String, String)> {
    let output = Command::new(env!("CARGO_BIN_EXE_nuzky")).output().unwrap();
    let help = String::from_utf8(output.stderr).unwrap();
    let mut commands: Vec<(String, String)> = Vec::new();
    for line in help.lines() {
        if let Some(command) = line.strip_prefix("  nuzky ") {
            let words =
                command.split_whitespace().take_while(|word| word.starts_with(|c: char| c.is_ascii_lowercase()));
            let words = command.split("   ").next().unwrap().split_whitespace().take(words.count());
            commands.push((words.collect::<Vec<_>>().join(" "), format!("nuzky {command}")));
        } else if let (Some(line), Some((_, text))) = (line.strip_prefix("  "), commands.last_mut()) {
            write!(text, "\n{line}").unwrap();
        }
    }
    commands
}

fn usage(help: &str) -> String {
    let (mut synopsis, mut about) = (Vec::new(), Vec::new());
    for line in help.lines() {
        if line.starts_with("nuzky ") {
            let (command, words) = line.split_once("   ").unwrap_or((line, ""));
            synopsis.push(command.trim_end().to_owned());
            about.extend(Some(words.trim()).filter(|words| !words.is_empty()));
        } else if about.is_empty() && line.trim_start().starts_with('[') {
            synopsis.push(line.to_owned());
        } else {
            about.push(line.trim());
        }
    }
    let about = about.iter().map(|line| plain(line)).collect::<Vec<_>>().join("\\\n");
    let about = if about.is_empty() { about } else { format!("{about}\n\n") };
    format!("```text\n{}\n```\n\n{about}", synopsis.join("\n"))
}

fn cli_page(problems: &mut Vec<String>) -> String {
    let notes: CliNotes = notes("docs/reference/cli.json");
    let commands = commands();
    let entries: Vec<&CommandNote> = notes.groups.iter().flat_map(|group| &group.entries).collect();
    let explained = |words: &str| {
        let covers = |note: &&&CommandNote| words == note.name || words.starts_with(&format!("{} ", note.name));
        entries.iter().filter(covers).max_by_key(|note| note.name.len()).map(|note| note.name.as_str())
    };
    for (words, _) in commands.iter().filter(|(words, _)| explained(words).is_none()) {
        problems.push(format!(
            "docs/reference/cli.json has no entry for `nuzky {words}`. Run it once, then add under the group it belongs to:\n{}",
            compact(
                &json!({"name": words, "summary": "What it is for, in a sentence or two.", "writes": "What it changes on the disk, or Nothing.",
                    "output": "What it prints and where.", "errors": "What makes it fail.", "example": format!("nuzky {words}"), "result": ""}),
                0
            )
        ));
    }
    let main = std::fs::read_to_string(root().join("crates/cli/src/lib.rs")).unwrap();
    let dispatch = &main[main
        .find(
            "
pub fn run(",
        )
        .unwrap()..];
    for word in dispatch.lines().filter_map(|line| line.strip_prefix("        [\"")?.split('"').next()) {
        if word != "plugin-sandbox" && !commands.iter().any(|(words, _)| words.split(' ').next() == Some(word)) {
            problems.push(format!(
                "`nuzky {word}` works but the help does not name it: add it to USAGE in crates/cli/src."
            ));
        }
    }
    let mut out = format!(
        "<!-- Generated by crates/cli/tests/cli/reference.rs. Do not edit this page: change the command's help or docs/reference/cli.json, then run\n     {WRITE} -->\n\n\
         # Command line\n\n\
         Every command of `nuzky`, the program that works on project files without a window. It comes with Nuzky from 0.1.22 on: \
         [Automate Nuzky](AUTOMATION.md#the-command-line) says how to get it into your terminal. `nuzky mcp` is the same as `nuzky-app mcp`.\n\n\
         The usage of each command is the program's own help, which `nuzky` without arguments prints. Every example was run; \
         `…` stands for output that was left out.\n\n\
         ## What holds for every command\n\n\
         - A command that works exits with 0. One that fails exits with 1 and says why on the standard error, starting with `Error:`; a command it does not know prints the whole help there.\n\
         - Results meant for a program are JSON on the standard output. Progress, warnings and most `Wrote …` lines go to the standard error, and their words can change.\n\
         - Your source video, sound and pictures are never changed. A command that changes a project needs it closed in Nuzky and saves it at once. Each command is one step of the project's history, so Versions in the app or the MCP tool `undo_to` takes it back.\n\
         - A `<clip id>` is the `id` of a clip in the project file, or in the MCP tool `get_state`.\n\
         - A project can have several timelines. A command works on the open one, or with `--timeline <name or id>` on another, which leaves the open one open.\n\
         - Times are in seconds. The MCP tools use microseconds.\n\n\
         ## Contents\n\n"
    );
    let anchor = |name: &str| format!("[`{name}`](#nuzky-{})", name.replace(' ', "-"));
    for group in &notes.groups {
        let names: Vec<_> = group.entries.iter().map(|note| anchor(&note.name)).collect();
        writeln!(out, "- **{}:** {}", group.title, names.join(", ")).unwrap();
    }
    out.push('\n');
    for group in &notes.groups {
        write!(out, "## {}\n\n", group.title).unwrap();
        if !group.about.is_empty() {
            write!(out, "{}\n\n", group.about).unwrap();
        }
        for note in &group.entries {
            let name = &note.name;
            let usages: Vec<_> = commands
                .iter()
                .filter(|(words, _)| explained(words) == Some(name))
                .map(|(_, help)| usage(help))
                .collect();
            if usages.is_empty() {
                problems.push(format!("docs/reference/cli.json describes `nuzky {name}`, which the help does not name any more. Remove its entry."));
            }
            if !["nuzky", "cli"].iter().any(|program| note.example.contains(&format!("{program} {name}"))) {
                problems.push(format!("docs/reference/cli.json: the example of `nuzky {name}` does not run it."));
            }
            write!(out, "### nuzky {name}\n\n{}\n\n{}", note.summary, usages.concat()).unwrap();
            if !note.unstable.is_empty() {
                write!(out, "**Not settled yet:** {}\n\n", note.unstable).unwrap();
            }
            write!(
                out,
                "**Writes:** {}\n\n**Output:** {}\n\n**Errors:** {}\n\n",
                note.writes, note.output, note.errors
            )
            .unwrap();
            write!(out, "**Example**\n\n```sh\n{}\n```\n\n", note.example).unwrap();
            if !note.result.is_empty() {
                write!(out, "```text\n{}\n```\n\n", note.result).unwrap();
            }
        }
    }
    out
}

#[test]
fn reference_matches_the_tools_and_commands() {
    let mut problems = Vec::new();
    let pages = [("docs/MCP.md", mcp_page(&mut problems)), ("docs/CLI.md", cli_page(&mut problems))];
    assert!(
        problems.is_empty(),
        "The reference of the MCP tools and commands needs a few words from you:\n\n- {}\n\nThen write the pages again with\n\n    {WRITE}\n",
        problems.join("\n- ")
    );
    for (page, text) in pages {
        let path = root().join(page);
        let text = format!("{}\n", text.trim_end());
        if std::env::var_os("NUZKY_WRITE_REFERENCE").is_some() {
            std::fs::write(&path, &text).unwrap();
        }
        let written = std::fs::read_to_string(&path).unwrap_or_default();
        let line = text.lines().zip(written.lines()).take_while(|(a, b)| a == b).count();
        assert!(
            written == text,
            "{page} is out of date: a tool or a command changed. Line {} should be\n\n    {}\n\nWrite the page again and commit it:\n\n    {WRITE}\n",
            line + 1,
            text.lines().nth(line).unwrap_or("(the end of the page)")
        );
    }
}
