// Writes icons.blood: a constant for every lucide icon the React app draws, by its place in fonts/lucide.woff2.
// Run it with the codepoints.json of lucide-static in the version of fonts/lucide.woff2, and names to add:
//   node blood/ui/icons.mjs <codepoints.json> [name ...]
import { readdirSync, readFileSync, writeFileSync } from 'node:fs';
import path from 'node:path';

const root = path.join(import.meta.dirname, '..', '..');
const [table, ...extra] = process.argv.slice(2);
const places = JSON.parse(readFileSync(table, 'utf8'));
const kebab = (name) => name.replace(/([a-z])([A-Z0-9])/g, '$1-$2').replace(/([A-Z0-9])([A-Z][a-z])/g, '$1-$2').replace(/([0-9])([a-zA-Z])/g, '$1-$2').toLowerCase();
const RENAMED = { 'alert-circle': 'circle-alert', 'alert-triangle': 'triangle-alert', 'check-circle-2': 'circle-check', 'help-circle': 'circle-question-mark', 'bar-chart-3': 'chart-column', 'loader-2': 'loader-circle' };
const used = new Set(extra);
for (const file of readdirSync(path.join(root, 'src'), { recursive: true })) {
  if (!/\.tsx?$/.test(file)) continue;
  for (const [, names] of readFileSync(path.join(root, 'src', file), 'utf8').matchAll(/import \{([^}]*)\} from "lucide-react"/g)) {
    for (const name of names.split(',').map((n) => n.trim()).filter((n) => n && !n.startsWith('type '))) used.add(kebab(name.replace(/ as .*/, '').replace(/Icon$/, '')));
  }
}
const missing = [...used].filter((n) => !(n in places) && !(RENAMED[n] in places));
if (missing.length) console.error(`Not in the font: ${missing.join(', ')}`);
const lines = [...used].filter((n) => !missing.includes(n)).sort()
  .map((n) => `pub const ${n.toUpperCase().replaceAll('-', '_')}: nz.ui.kit.Icon = nz.ui.kit.Icon { place: 0x${(places[n] ?? places[RENAMED[n]]).toString(16)} }`);
writeFileSync(path.join(import.meta.dirname, 'icons.blood'), `/// The lucide icons Nuzky draws, named as lucide names them. Written by icons.mjs.\nnamespace nz.ui.icons\n\n${lines.join('\n')}\n`);
console.log(`${lines.length} icons`);
