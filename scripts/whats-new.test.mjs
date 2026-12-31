import test from 'node:test';
import assert from 'node:assert/strict';
import { readdirSync, readFileSync } from 'node:fs';
import path from 'node:path';

const root = path.join(import.meta.dirname, '..');
const read = (file) => readFileSync(path.join(root, file), 'utf8').replace(/\r\n/g, '\n');
const dir = 'src/whats-new';
const phoneDir = 'mobile/whats-new';

/** The `## What's new` and `## Fixes` sections of a notes text, each with its list as written. */
function sections(text) {
  return text
    .split(/^## /m)
    .slice(1)
    .map((s) => [s.slice(0, s.indexOf('\n')).trim(), s.slice(s.indexOf('\n')).trim()])
    .filter(([title]) => title === "What's new" || title === 'Fixes');
}

test("this version's What's new and Fixes in the app are the ones in its release notes", () => {
  const version = JSON.parse(read('package.json')).version;
  const file = `${dir}/${version}.md`;
  const notes = readdirSync(path.join(root, dir));
  assert.ok(notes.includes(`${version}.md`), `${file} is missing: copy the What's new and Fixes of scripts/release-notes.md there, after a date: line, so What's new in the app shows them.`);
  assert.deepEqual(sections(read(file)), sections(read('scripts/release-notes.md')), `${file} differs from scripts/release-notes.md: What's new in the app shows ${file}, the release page the other.`);
});

test("the phone app's version has its notes", () => {
  const { version } = JSON.parse(read('mobile/app.json')).expo;
  assert.ok(readdirSync(path.join(root, phoneDir)).includes(`${version}.md`), `${phoneDir}/${version}.md is missing: write there what this version brings to the phone, so What's new on the phone shows it.`);
});

test('every notes file the apps show has its date and the sections they draw', () => {
  for (const file of [dir, phoneDir].flatMap((folder) => readdirSync(path.join(root, folder)).map((name) => `${folder}/${name}`))) {
    const text = read(file);
    assert.match(path.basename(file), /^\d+\.\d+\.\d+(-[\w.]+)?\.md$/, `${file}: the name is the version it describes`);
    assert.match(text, /^---\ndate: \d{4}-\d{2}-\d{2}\n---\n/, `${file} starts with ---, date: YYYY-MM-DD and --- lines`);
    const found = text.split('\n').filter((l) => l.startsWith('## '));
    assert.ok(found[0] === "## What's new" && found.every((l) => l === "## What's new" || l === '## Fixes'), `${file} has ## What's new, then optionally ## Fixes, and no other section: ${found.join(', ')}`);
    for (const [title, list] of sections(text)) {
      if (title === 'Fixes') assert.ok(list.split('\n').every((l) => l.startsWith('- ')), `${file}: every line of Fixes is one "- " item`);
      else {
        assert.match(`${list}\n`, /^(- \*\*.+\.\*\*\n(  - .+\n)+)+$/, `${file}: What's new is features, each "- **Name.**" with its points under it as "  - " lines`);
        const long = list.split('\n').filter((l) => l.length > 150);
        assert.deepEqual(long, [], `${file}: a point is one short thing, at most 150 characters; split or cut these`);
      }
    }
  }
});
