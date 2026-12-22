import test from 'node:test';
import assert from 'node:assert/strict';
import { readdirSync, readFileSync } from 'node:fs';
import path from 'node:path';

const root = path.join(import.meta.dirname, '..');
const read = (file) => readFileSync(path.join(root, file), 'utf8').replace(/\r\n/g, '\n');
const dir = 'src/whats-new';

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

test('every notes file the app shows has its date and the sections it draws', () => {
  for (const name of readdirSync(path.join(root, dir)).filter((name) => name !== 'phone.json')) {
    const text = read(`${dir}/${name}`);
    assert.match(name, /^\d+\.\d+\.\d+(-[\w.]+)?\.md$/, `${dir}/${name}: the name is the version it describes`);
    assert.match(text, /^---\ndate: \d{4}-\d{2}-\d{2}\n---\n/, `${dir}/${name} starts with ---, date: YYYY-MM-DD and --- lines`);
    const found = text.split('\n').filter((l) => l.startsWith('## '));
    assert.ok(found[0] === "## What's new" && found.every((l) => l === "## What's new" || l === '## Fixes'), `${dir}/${name} has ## What's new, then optionally ## Fixes, and no other section: ${found.join(', ')}`);
    const items = sections(text).flatMap(([, list]) => list.split('\n'));
    assert.ok(items.every((l) => l.startsWith('- ')), `${dir}/${name}: every line of a section is one "- " item`);
  }
});

test('phone.json says of every entry since the first phone app whether the phone shows it', () => {
  const phone = JSON.parse(read(`${dir}/phone.json`));
  const number = (version) => version.split('-')[0].split('.').reduce((n, part) => n * 1000 + Number(part), 0);
  const first = Math.min(...Object.keys(phone).map(number));
  const versions = readdirSync(path.join(root, dir)).filter((name) => name.endsWith('.md')).map((name) => name.slice(0, -3));
  assert.deepEqual(Object.keys(phone).filter((version) => !versions.includes(version)), [], `${dir}/phone.json names versions without notes`);
  for (const version of versions.filter((version) => number(version) >= first)) {
    const items = sections(read(`${dir}/${version}.md`)).flatMap(([, list]) => list.split('\n')).map((l) => l.replace(/^- (\*\*)?/, ''));
    const starts = Object.keys(phone[version] ?? {});
    const undecided = items.filter((item) => starts.filter((start) => item.startsWith(start)).length !== 1);
    assert.deepEqual(undecided, [], `${dir}/phone.json, ${version}: name each entry once by how it starts, with true when the phone shows it, false when it is only about the computer, or the phone's own words when it names the computer's keys and places`);
    const idle = starts.filter((start) => !items.some((item) => item.startsWith(start)));
    assert.deepEqual(idle, [], `${dir}/phone.json, ${version}: no entry starts like this`);
  }
});
