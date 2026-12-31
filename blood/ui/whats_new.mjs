// Writes whats_new/released.blood: the notes of every released version, from src/whats-new/<version>.md. Run
// `node blood/ui/whats_new.mjs` after a release adds its notes. A test of the package fails while they are old.
import { readFileSync, readdirSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const here = dirname(fileURLToPath(import.meta.url));
const from = join(here, "../../src/whats-new");
const versions = readdirSync(from).filter((f) => f.endsWith(".md")).map((f) => f.slice(0, -3)).sort();
const raw = (text) => {
  const marks = "#".repeat(1 + Math.max(0, ...[...text.matchAll(/"(#*)/g)].map((m) => m[1].length)) + 1);
  return `r${marks}"${text}"${marks}`;
};
const body = `/// The notes of every released version, written by \`node blood/ui/whats_new.mjs\` from src/whats-new. Do not edit it.
namespace nz.ui.whats_new

pub const VERSIONS: [str; ${versions.length}] = [${versions.map((v) => `"${v}"`).join(", ")}]

/// The notes file of a version, empty for one without.
fn text_of(version: str) -> str {
    match version {
${versions.map((v) => `        "${v}" => ${raw(readFileSync(join(from, `${v}.md`), "utf8"))}`).join("\n")}
        _ => ""
    }
}
`;
writeFileSync(join(here, "whats_new/released.blood"), body);
console.log(`${versions.length} versions`);
