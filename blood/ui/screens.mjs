// Writes screens.blood: the list of the screens, which are the files here that declare `pub struct State`. Run
// `node blood/ui/screens.mjs` after adding or removing one, or one of its functions; when the list conflicts in a merge,
// take either side and run it again. A test of the package fails while the list is old.
import { readFileSync, readdirSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const here = dirname(fileURLToPath(import.meta.url));
const OUT = join(here, "screens.blood");
const files = readdirSync(here, { recursive: true }).filter((f) => f.endsWith(".blood") && !f.endsWith("_tests.blood") && !f.startsWith("kit")).sort();
const screens = files.flatMap((f) => {
  const text = readFileSync(join(here, f), "utf8");
  const space = /^namespace (nz\.ui\.[\w.]+)$/m.exec(text)?.[1];
  if (!space || !/^pub struct State\b/m.test(text)) return [];
  const field = space.slice("nz.ui.".length).replaceAll(".", "_");
  const has = (name) => new RegExp(`^pub fn ${name}\\(`, "m").test(text);
  const place = /^pub const PLACE: nz\.ui\.Place = \.(\w+)$/m.exec(text)?.[1] ?? null;
  if (has("draw") !== !!place) throw new Error(`${f}: a screen that draws says where with \`pub const PLACE: nz.ui.Place = .…\``);
  return [{ space, field, name: field.replace(/(^|_)(\w)/g, (_, __, c) => c.toUpperCase()), has, place, msg: /^pub enum Msg\b/m.test(text), order: Number(/^pub const ORDER: i64 = (-?\d+)$/m.exec(text)?.[1] ?? 0) }];
});
const talking = screens.filter((s) => s.msg);
const arm = (f, call, none = "_ => ()") => [...talking.filter((s) => s.has(f)).map((s) => `        .${s.name}(own) => ${s.space}.${call}`), ...(talking.every((s) => s.has(f)) ? [] : [`        ${none}`])].join("\n");
const each = (f, line) => screens.filter((s) => s.has(f)).map((s) => `    ${line(s)}`).join("\n");
const places = [...new Set(screens.flatMap((s) => s.place ?? []))].sort();
const known = /enum Place \{\n(.*?)\n\}/s.exec(readFileSync(join(here, "frame.blood"), "utf8"))[1].match(/^    \w+$/gm).length;
const rest = (line) => (places.length < known ? `\n        ${line}` : "");
const body = `/// The list of the screens, written by \`node blood/ui/screens.mjs\` from the files that declare \`pub struct State\`. Do not
/// edit it: docs/BLOOD-PORT.md, Interface, shows what a screen's file holds.
namespace nz.ui.screens

/// What each screen keeps for itself.
pub struct Screens {
${screens.map((s) => `    pub ${s.field}: ${s.space}.State = ${s.space}.State {}`).join("\n")}
}

/// The messages of each screen.
pub enum Msg {
${talking.map((s) => `    ${s.name}(${s.space}.Msg)`).join("\n")}
}

fn update(mut e: nz.ui.Editor, move m: Msg) {
    match move m {
${arm("update", "update(mut e, move own)")}
    }
}

fn answered(mut e: nz.ui.Editor, move about: Msg, move answer: nz.app.api.Answer) {
    match move about {
${arm("answered", "answered(mut e, move own, move answer)")}
    }
}

fn due(e: nz.ui.Editor, m: Msg, epoch: Option<str>) -> nz.ui.Due {
    match m {
${arm("due", "due(e, own, epoch)", "_ => .Nothing")}
    }
}

fn colored(mut e: nz.ui.Editor, about: Msg, hex: str) {
    match about {
${arm("colored", "colored(mut e, own, hex)")}
    }
}

fn heard(mut e: nz.ui.Editor, news: nz.ui.News) {
${each("heard", (s) => `${s.space}.heard(mut e, news)`)}
}

fn wanted(mut e: nz.ui.Editor, picture: str) {
${each("wanted", (s) => `${s.space}.wanted(mut e, picture)`)}
}

fn wanted_film(mut e: nz.ui.Editor, film: str) {
${each("wanted_film", (s) => `${s.space}.wanted_film(mut e, film)`)}
}

fn gathered(mut e: nz.ui.Editor) {
${each("gathered", (s) => `${s.space}.gathered(mut e)`)}
}

fn lands(e: nz.ui.Editor, x: f32, y: f32, media: Option<nz.ui.drop.Media>) -> Option<nz.ui.drop.Target> {
${[...screens].sort((a, b) => Number(b.place === "Tab") - Number(a.place === "Tab")).filter((s) => s.has("lands")).map((s) => `    if ${s.space}.lands(e, x, y, media) is .Some(t) { return .Some(t.clone()) }`).join("\n")}
    .None
}

fn key(mut e: nz.ui.Editor, a: nz.ui.keys.Action, held: bool) -> bool {
${each("key", (s) => `if ${s.has("shows") ? `${s.space}.shows(e) && ` : ""}${s.space}.key(mut e, a, held) { return true }`)}
    false
}

fn escape(mut e: nz.ui.Editor) -> bool {
${each("escape", (s) => `if ${s.has("shows") ? `${s.space}.shows(e) && ` : ""}${s.space}.escape(mut e) { return true }`)}
    false
}

/// Draws the screens of a place that show now, one after the other.
pub fn hang(place: nz.ui.Place, e: nz.ui.Editor, mut u: nz.ui.kit.Ui<nz.ui.Msg>) {
    match place {
${places.map((p) => `        .${p} => {\n${screens.filter((s) => s.place === p).sort((a, b) => a.order - b.order).map((s) => `            ${s.has("shows") ? `if ${s.space}.shows(e) { ${s.space}.draw(e, mut u) }` : `${s.space}.draw(e, mut u)`}`).join("\n")}\n        }`).join("\n")}${rest("_ => ()")}
    }
}

/// Whether anything shows in a place, so that the frame can leave it out.
pub fn any(place: nz.ui.Place, e: nz.ui.Editor) -> bool {
    match place {
${places.map((p) => `        .${p} => ${screens.filter((s) => s.place === p).map((s) => (s.has("shows") ? `${s.space}.shows(e)` : "true")).join(" || ")}`).join("\n")}${rest("_ => false")}
    }
}
`;
writeFileSync(OUT, body.replace(/\{\n\n\}/g, "{}").replace(/\{\n\n/g, "{\n"));
console.log(`${screens.length} screens`);
