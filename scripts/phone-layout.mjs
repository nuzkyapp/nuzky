// Checks where the phone app's editor puts its parts: node scripts/phone-layout.mjs [git ref]
// On Android's folding phones and tablets nothing leaves the window, lies under a bar of the system, over another part or
// on a fold that separates the window. With a ref, iPhone Duo's layouts must equal those of that commit.
import { execFileSync } from 'node:child_process';
import { readFileSync } from 'node:fs';
import { createRequire } from 'node:module';

const root = new URL('..', import.meta.url);
const ts = createRequire(new URL('mobile/package.json', root))('typescript');

/** `layout.tsx`, `places.ts` and `Rail.tsx` of a commit or of the working tree, as `os` runs them. */
function load(os, ref) {
  const stubs = {
    'react-native': { Platform: { OS: os }, PixelRatio: { get: () => 1 }, StyleSheet: { create: (styles) => styles } },
    './theme': { color: {}, font: {} },
    react: { createContext: () => ({}) },
    zustand: { create: () => () => {} },
  };
  const read = (path) => (ref ? execFileSync('git', ['show', `${ref}:${path}`], { cwd: root, encoding: 'utf8' }) : readFileSync(new URL(path, root), 'utf8'));
  const run = (path, others = {}) => {
    const { outputText } = ts.transpileModule(read(path), {
      fileName: path,
      compilerOptions: { module: ts.ModuleKind.CommonJS, target: ts.ScriptTarget.ES2022, jsx: ts.JsxEmit.ReactJSX },
    });
    const module = { exports: {} };
    new Function('module', 'exports', 'require', outputText)(module, module.exports, (name) => others[name] ?? stubs[name] ?? {});
    return module.exports;
  };
  const layout = run('mobile/src/layout.tsx');
  return { ...layout, ...run('mobile/src/editor/places.ts', { '../layout': layout }), ...run('mobile/src/Rail.tsx', { './layout': layout }) };
}

const ASPECTS = [9 / 16, 4 / 5, 1, 16 / 9, 2.39];
const OPEN = ['nothing', 'panel', 'words', 'reading'];

/** Every state of the editor in a window. */
function* states(app, width, height, insets, fold, keyboard) {
  const layout = app.layoutOf({ width, height }, insets, fold);
  const side = insets.left > insets.right ? 'left' : 'right';
  const whole = { width, height, insets, layout, side, ...(fold && { fold }) };
  if (layout === 'phone') return yield { layout, whole };
  for (const aspect of ASPECTS)
    for (const open of OPEN) {
      const reading = open === 'reading';
      for (const covered of open === 'nothing' || reading ? [0] : [0, keyboard])
        for (const words of covered && open === 'panel' ? [false, true] : [false])
          yield { layout, whole, aspect, open, tools: app.toolsThatFit(whole, 2, 1), keyboard: covered, words, places: app.placesOf({ whole, aspect, open: reading ? 'panel' : open, keyboard: covered, words, reading }) };
    }
}

const problems = new Map();
const say = (name, state, what) => {
  const key = `${name.split(',')[0]}, ${state.layout}: ${what}`;
  const { times = 0, example = `${name}, ${state.aspect?.toFixed(2)}, ${state.open}${state.keyboard ? ', keyboard' : ''}` } = problems.get(key) ?? {};
  problems.set(key, { times: times + 1, example });
};
/** The name over the page of the Transcript, and the dock over the lanes, which end above it. */
const MEANT = new Set(['title panel', 'timeline dock']);
const around = ({ left, top, width, height }) => ({ left: left - 1, top: top - 1, width: width + 2, height: height + 2 });
const meets = (a, b) =>
  a.left < b.left + b.width - 0.5 && b.left < a.left + a.width - 0.5 && a.top < b.top + b.height - 0.5 && b.top < a.top + a.height - 0.5;

const android = load('android');
/** What is open, its size, its bars with gestures and with three buttons, and the layouts flat, as a book and on a table.
 * The Pixels' are measured in the emulator, the others follow from their screens. */
const WINDOWS = [
  ['Pixel 10 Pro Fold', 852, 883, 56, 'pages', 'pages'],
  ['Pixel 10 Pro Fold, turned', 883, 852, 36, 'pages', 'stacked'],
  ['Galaxy Z Fold 7', 750, 832, 36, 'pages', 'pages'],
  ['Galaxy Z Fold 7, turned', 832, 750, 36, 'pages', 'stacked'],
  ['Galaxy Z Fold 6', 707, 823, 36, 'pages', 'pages'],
  ['Galaxy Z Fold 6, turned', 823, 707, 36, 'pages', 'stacked'],
  ['Pixel Fold', 841, 701, 24, 'pages', 'pages'],
  ['Pixel Fold, turned', 701, 841, 24, 'pages', 'stacked'],
  ['Tablet', 1280, 800, 24, 'pages', 'pages'],
  ['Tablet, upright', 800, 1280, 24, 'stacked', 'stacked'],
  ['Phone', 411, 923, 52, 'phone', 'phone'],
  ['Phone, sideways', 923, 411, 24, 'phone', 'phone'],
  ['Galaxy Z Flip 7', 411, 960, 36, 'phone', 'phone'],
  ['Half of a Pixel 10 Pro Fold', 421, 883, 56, 'phone', 'phone'],
];
let narrowest = Infinity;
let count = 0;
for (const [name, width, height, top, flat, folded] of WINDOWS)
  for (const bottom of [24, 32, 56])
    for (const gap of [null, 0, 34]) {
      const across = folded === 'stacked' || /Flip/.test(name);
      const middle = (across ? height : width) / 2 - (gap ?? 0) / 2;
      const fold = gap === null ? null : across ? { left: 0, top: middle, width, height: gap, across } : { left: middle, top: 0, width: gap, height, across };
      const at = `${name}${fold ? `, folded by ${gap}` : ''}, ${bottom} under it`;
      for (const state of states(android, width, height, { top, bottom, left: 0, right: 0 }, fold, 330)) {
        count++;
        const { layout, places, keyboard, open, tools } = state;
        if (layout !== (fold ? folded : flat)) say(at, state, `expected ${fold ? folded : flat}`);
        if (!places) continue;
        if (layout === 'pages' && tools < 5) say(at, state, `only ${tools} tools fit over Delete`);
        const { title, video, transport, timeline, panel, film, dock, script } = places;
        const buttons = places.buttons?.kind === 'row' ? places.buttons : null;
        const parts = Object.entries({ title, video, transport, timeline, panel, film, dock, script }).filter(([, rect]) => rect);
        const edge = layout === 'pages' ? width - android.RAIL : width;
        for (const [part, rect] of [...parts, ['buttons', buttons]].filter(([, r]) => r)) {
          if (rect.left < 0 || rect.left + rect.width > edge + 0.5) say(at, state, `${part} leaves the sides`);
          const under = part === 'timeline' && layout === 'stacked' ? 0 : bottom;
          if (rect.top < top || rect.top + rect.height > height - under + 0.5) say(at, state, `${part} lies under a bar`);
          if (rect.width < 100 || rect.height < 28) say(at, state, `${part} is only ${Math.round(rect.width)} x ${Math.round(rect.height)}`);
          const pressed = part !== 'video' && part !== 'timeline' && part !== 'film';
          if (fold && pressed && part !== 'buttons' && !(part === 'panel' && places.page) && meets(rect, around(fold))) say(at, state, `${part} lies on the fold`);
        }
        if (places.buttons?.kind === 'column') {
          const shown = Math.min(video.width, video.height * state.aspect);
          if (video.left + (video.width - shown) / 2 < places.buttons.left + 44) say(at, state, "the preview's buttons lie on the video");
        }
        for (const [i, [part, rect]] of parts.entries())
          for (const [other, that] of parts.slice(i + 1)) if (meets(rect, that) && !MEANT.has(`${part} ${other}`)) say(at, state, `${part} lies over ${other}`);
        if (keyboard && panel && !places.page && panel.top + panel.height > height - keyboard) say(at, state, 'the panel lies under the keyboard');
        if (panel && !places.page) {
          narrowest = Math.min(narrowest, panel.width);
          if (panel.height < 120) say(at, state, `the panel is only ${Math.round(panel.height)} tall`);
        }
        if (open === 'panel' && !panel) say(at, state, 'no panel');
      }
    }
console.log(`Android: ${count} states, the narrowest panel ${Math.round(narrowest)}`);

const ref = process.argv[2];
if (ref) {
  const [now, then] = [load('ios'), load('ios', ref)];
  const duo = [
    ['closed', 466, 678, { top: 0, bottom: 34, left: 0, right: 84 }],
    ['closed, turned', 678, 466, { top: 0, bottom: 34, left: 0, right: 84 }],
    ['closed, turned the other way', 678, 466, { top: 0, bottom: 34, left: 84, right: 0 }],
    ['open', 951, 669, { top: 0, bottom: 34, left: 0, right: 84 }],
    ['open, controls at the left', 951, 669, { top: 0, bottom: 34, left: 84, right: 0 }],
    ['upright', 669, 951, { top: 82, bottom: 34, left: 0, right: 0 }],
  ];
  let same = 0;
  for (const [name, width, height, insets] of duo) {
    const old = [...states(then, width, height, insets, null, 300)];
    for (const [i, state] of [...states(now, width, height, insets, null, 300)].entries())
      if (JSON.stringify(state) === JSON.stringify(old[i])) same++;
      else say(`iPhone Duo ${name}`, state, `differs from ${ref}`);
    const places = [now, then].map((app) => JSON.stringify(app.pageOf({ width, height, insets, layout: app.layoutOf({ width, height }, insets), side: insets.left ? 'left' : 'right' })));
    if (places[0] !== places[1]) say(`iPhone Duo ${name}`, {}, 'the page of other screens differs');
  }
  console.log(`iPhone Duo: ${same} states equal those of ${ref}`);
}
for (const [what, { times, example }] of problems) console.log(`${what} (${times}×, as ${example})`);
process.exitCode = problems.size ? 1 : 0;
