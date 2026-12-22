import test from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { registerHooks } from 'node:module';
import path from 'node:path';

// The app's own imports leave the extension out, which Vite and Metro add.
registerHooks({ resolve: (specifier, context, next) => next(/^\.\.?\/[^.]+$/.test(specifier) ? `${specifier}.ts` : specifier, context) });
const { HIDDEN, OFFER, settled, stepTitle, withCall } = await import('../src/lib/agentSteps.ts');

const read = (file) => readFileSync(path.join(import.meta.dirname, '..', file), 'utf8');
const rows = (items) => items.filter((it) => it.kind === 'steps').flatMap((it) => it.steps.map((s) => `${s.title}: ${s.status}`));
/** Plays tool calls as `[id, tool, status, input]` into a conversation. */
const play = (calls, items = [{ kind: 'user' }]) => calls.reduce((now, [id, name, status, input]) => (id === 'item' ? [...now, name] : withCall(now, { id, name, status, input })), items);

test('every tool and analysis an agent can call has a step title in plain words', () => {
  const tools = [...read('crates/mcp/src/lib.rs').matchAll(/tool::<[^>]+>\(\s*"([a-z_]+)"/g)].map(([, name]) => name);
  assert.ok(tools.length > 40, `found only ${tools.length} tools; the pattern no longer matches crates/mcp/src/lib.rs`);
  const titles = read('src/lib/agentSteps.ts');
  const untitled = tools.filter((tool) => tool !== 'analyze' && tool !== OFFER && !HIDDEN.has(tool) && !new RegExp(`^  ${tool}: `, 'm').test(titles));
  assert.deepEqual(untitled, [], `give ${untitled.join(', ')} a title in src/lib/agentSteps.ts`);
  const kinds = read('crates/mcp/src/params.rs').match(/pub enum AnalysisKind \{([^}]+)\}/)[1].match(/^ {4}[A-Z]\w+/gm).map((kind) => kind.trim().replace(/(?<!^)[A-Z]/g, '_$&').toLowerCase());
  assert.ok(kinds.length > 5, kinds.join(', '));
  assert.deepEqual(kinds.filter((kind) => stepTitle('analyze', { kind }) === stepTitle('analyze')), []);
  assert.equal(stepTitle('mcp__nuzky__get_waveform'), 'Listening to the sound');
  assert.equal(stepTitle('some_other_tool'), 'Some other tool');
});

// As in the demo of 2026-12-22: Claude asked for retakes and filler words before the speech was transcribed.
test('a call that failed and then worked leaves no failed step', () => {
  const early = play([
    ['1', 'mcp__nuzky__analyze', 'running'],
    ['1', 'mcp__nuzky__analyze', 'running', { kind: 'retakes' }],
    ['2', 'mcp__nuzky__analyze', 'running', { kind: 'fillers' }],
    ['1', 'mcp__nuzky__analyze', 'failed'],
    ['2', 'mcp__nuzky__analyze', 'failed'],
    ['3', 'mcp__nuzky__transcribe', 'done'],
  ]);
  assert.deepEqual(rows(early), ['Finding retakes: retrying', 'Finding filler words: retrying', 'Transcribing: done'], 'while the agent works nothing has failed yet');
  const done = play([['item', { kind: 'agent' }], ['4', 'mcp__nuzky__analyze', 'done', { kind: 'retakes' }]], early);
  assert.deepEqual(rows(settled(done, 'done')), ['Finding filler words: failed', 'Transcribing: done', 'Finding retakes: done'], 'what the agent never managed has');
});

test('a look the agent went on without is skipped, an import that never worked has failed', () => {
  const add = (items, id, status, path) => withCall(items, { id, name: 'import_media', status, input: { paths: [path] } });
  const file = (path) => add([{ kind: 'user' }], '1', 'failed', path);
  assert.deepEqual(rows(settled(play([['1', 'get_waveform', 'failed']]), 'done')), ['Listening to the sound: skipped']);
  const other = add(file('/x/a.mp4'), '2', 'done', '/x/b.mp4');
  assert.deepEqual(rows(settled(other, 'done')), ['Importing media: failed', 'Importing media: done'], 'another file does not make up for it');
  const again = add(file('/x/a.mp4'), '2', 'done', '/y/a.mp4');
  assert.deepEqual(rows(again), ['Importing media: done']);
});

test('a message sent while a step runs neither doubles the step nor keeps an earlier failure', () => {
  const sent = play([['1', 'analyze', 'failed', { kind: 'fillers' }], ['2', 'analyze', 'running', { kind: 'retakes' }], ['item', { kind: 'user' }], ['2', 'analyze', 'done'], ['3', 'analyze', 'done', { kind: 'fillers' }]]);
  assert.deepEqual(rows(settled(sent, 'done')), ['Finding retakes: done', 'Finding filler words: done']);
});

test('a call stays one step when its run ended meanwhile, and earlier messages keep theirs', () => {
  const cut = play([['1', 'rough_cut', 'running', {}], ['item', { kind: 'run' }], ['1', 'rough_cut', 'done']]);
  assert.deepEqual(rows(cut), ['Making the rough cut: done']);
  const before = settled(play([['1', 'analyze', 'failed', { kind: 'beats' }]]), 'done');
  assert.deepEqual(rows(play([['2', 'analyze', 'done', { kind: 'beats' }]], [...before, { kind: 'user' }])), ['Finding the beat: failed', 'Finding the beat: done']);
});
