#!/usr/bin/env node
// Writes mobile/src/licences.json, what Settings › Licences of the phone app shows: Nuzky's own licence and those of
// everything the app ships. The engine's build scripts run it, so the list follows Cargo.lock and
// mobile/package-lock.json; the file is committed, because the app's bundle needs it without a build of the engine.
// The libraries that come with Expo and React Native as built code are named in scripts/mobile-licences/.
import { execFileSync } from 'node:child_process';
import { existsSync, readFileSync, readdirSync, statSync, writeFileSync } from 'node:fs';
import path from 'node:path';

import { depsDir, VERSION as ORT_VERSION } from './fetch-onnxruntime.mjs';

const root = path.join(import.meta.dirname, '..');
const mobile = path.join(root, 'mobile');
const read = (file) => readFileSync(file, 'utf8').replace(/\r\n?/g, '\n').trim();
const NAMES = /^(licen[cs]e|copying|unlicense)/i;

// Texts, each kept once; a licence that differs only in its copyright lines shares the rest with the others.
const texts = [];
const known = new Map();
function keep(text) {
  const same = text.replace(/\s+/g, ' ').trim();
  if (!known.has(same)) known.set(same, texts.push(text.trim()) - 1);
  return known.get(same);
}
const COPYRIGHT = /^\W*(copyright\b|\(c\)|©).*/i;
function parts(text) {
  const lines = text.split('\n');
  const first = lines.findIndex((line) => COPYRIGHT.test(line));
  // Long licences speak of copyright in their own text; only short ones start with whose it is.
  if (text.length > 6000 || first < 0 || first > 12) return { by: [], text: keep(text) };
  const by = lines.filter((line) => COPYRIGHT.test(line)).map((line) => line.trim());
  return { by, text: keep(lines.filter((line) => !COPYRIGHT.test(line)).join('\n').replace(/\n{3,}/g, '\n\n')) };
}

const entry = ({ name, version = null, licence, url = null, system = null }, licences) => ({
  name,
  version,
  licence,
  url,
  ...(system && { system }),
  texts: licences.map(parts),
});
const fromFiles = (about, files) => entry(about, files.map(read));

/** The licence files of the package in `dir`; of several to choose from, MIT alone. */
function licenceFiles(dir) {
  const files = readdirSync(dir).filter((name) => NAMES.test(name) && statSync(path.join(dir, name)).isFile());
  const mit = files.find((name) => /mit/i.test(name));
  return (mit ? [mit] : files).map((name) => path.join(dir, name));
}

const cargo = (...args) => execFileSync('cargo', args, { cwd: root, encoding: 'utf8', maxBuffer: 1 << 28 });

function crates() {
  const packages = new Map(
    JSON.parse(cargo('metadata', '--locked', '--format-version', '1')).packages.map((p) => [`${p.name} v${p.version}`, p]),
  );
  const found = new Map();
  for (const target of ['aarch64-apple-ios', 'aarch64-linux-android']) {
    const tree = cargo('tree', '--locked', '-p', 'nuzky-mobile', '-e', 'normal', '--target', target, '--prefix', 'none', '--format', '{p}');
    for (const line of tree.split('\n')) {
      const crate = packages.get(line.split(' ').slice(0, 2).join(' '));
      if (crate?.source) found.set(`${crate.name} ${crate.version}`, crate);
    }
  }
  return [...found.values()].sort((a, b) => a.name.localeCompare(b.name));
}

/** The packages whose code can reach the app's bundle: those `mobile/` imports, and what their own code imports. */
function packages() {
  const lock = JSON.parse(readFileSync(path.join(mobile, 'package-lock.json'), 'utf8')).packages;
  const IMPORT = /(?:from\s*|import\s*|require\(\s*)['"]((?:@[\w.-]+\/)?[\w-][\w.-]*)(?:\/[^'"]*)?['"]/g;
  // Folders with a package's tools, tests and native code.
  const ASIDE = new Set(['node_modules', '__tests__', '__mocks__', 'android', 'ios', 'plugin', 'cli', 'bin', 'scripts', 'jest', 'template']);
  const imports = (dir, into) => {
    for (const item of readdirSync(dir, { withFileTypes: true })) {
      const at = path.join(dir, item.name);
      if (item.isDirectory()) {
        if (!ASIDE.has(item.name)) imports(at, into);
      } else if (/\.(?:[cm]?js|jsx|tsx?)$/.test(item.name) && !/\.d\.ts$|\.(?:test|config)\./.test(item.name)) {
        for (const [, name] of readFileSync(at, 'utf8').matchAll(IMPORT)) into.add(name);
      }
    }
    return into;
  };
  const found = new Map();
  const next = [...['app', 'src', 'modules'].reduce((all, dir) => imports(path.join(mobile, dir), all), new Set())].map((name) => ['', name]);
  while (next.length > 0) {
    const [from, name] = next.pop();
    // The nearest copy above the package that imports it, as Node finds it.
    let at = from;
    while (!lock[`${at ? `${at}/` : ''}node_modules/${name}`]) {
      if (!at) break;
      at = at.includes('/node_modules/') ? at.slice(0, at.lastIndexOf('/node_modules/')) : '';
    }
    const key = `${at ? `${at}/` : ''}node_modules/${name}`;
    const about = lock[key];
    if (!about || about.dev || found.has(key) || !existsSync(path.join(mobile, key)) || TOOLS.test(name)) continue;
    found.set(key, { name, dir: path.join(mobile, key), ...about });
    for (const other of imports(path.join(mobile, key), new Set())) next.push([key, other]);
  }
  const once = new Map([...found.values()].map((p) => [`${p.name} ${p.version}`, p]));
  return [...once.values()].sort((a, b) => a.name.localeCompare(b.name));
}

/** Tools packages import where the app never runs them. */
const TOOLS =
  /^(?:@babel\/(?!runtime)|babel-|metro|@react-native\/(?:dev-middleware|codegen|metro|babel|community|gradle|debugger|jest)|@expo\/(?:cli|config|metro|dev|env|fingerprint|image-utils|json-file|osascript|package-manager|plist|prebuild|xcpretty|devcert|spawn|router-server|local-build|require-utils|schema|inline)|expo-modules-autolinking|expo-build-properties|expo-server$|typescript$|jest|react-dom$|react-server-dom|webpack|@testing-library|@types\/|eslint|prettier$|glob$|chalk$|ws$|debug$|ms$)/;

const ffmpeg = (() => {
  const script = read(path.join(root, 'scripts/ios/build-ffmpeg.sh'));
  const version = script.match(/^VERSION=(.+)$/m)[1];
  const built = [['ios', 'ios-arm64'], ['android', 'arm64-v8a']].map(([system, slice]) =>
    path.join(depsDir(), `ffmpeg-${system}-${version}-dav1d-lame`, slice, 'licenses'));
  const licences = built.find(existsSync);
  if (!licences) throw new Error(`FFmpeg ${version} is not built yet: run scripts/ios/build-ffmpeg.sh or scripts/android/build-ffmpeg.sh first.`);
  return { version, licence: path.join(licences, 'ffmpeg/COPYING.LGPLv2.1'), lame: path.join(licences, 'lame/COPYING') };
})();
const lameVersion = read(path.join(root, 'scripts/build-lame.sh')).match(/^VERSION=(.+)$/m)[1];
const ort = ['ios', 'android'].map((name) => path.join(depsDir(), `onnxruntime-${name}-${ORT_VERSION}`)).find(existsSync);
if (!ort) throw new Error('ONNX Runtime is not here yet: run node scripts/fetch-onnxruntime.mjs ios');

const rust = crates();
const whisper = path.join(path.dirname(rust.find((c) => c.name === 'whisper-rs-sys').manifest_path), 'whisper.cpp');
const assets = (...at) => path.join(root, 'assets', ...at);
const native = JSON.parse(read(path.join(root, 'scripts/mobile-licences/manifest.json')));
const repository = (url) => url?.replace(/^git\+/, '').replace(/^git:\/\//, 'https://').replace(/\.git$/, '') ?? null;
const family = (dir) => JSON.parse(read(assets('fonts', 'manifest.json'))).find((font) => font.file.startsWith(`${dir}/`))?.family;
const fonts = readdirSync(assets('fonts'), { withFileTypes: true })
  .filter((dir) => dir.isDirectory())
  .map((dir) => fromFiles({ name: family(dir.name) ?? 'Noto Color Emoji', licence: 'OFL-1.1' }, [assets('fonts', dir.name, 'OFL.txt')]));
const stickers = readdirSync(assets('stickers')).filter((name) => name.endsWith('.txt'));

const groups = [
  { title: null, items: [fromFiles({ name: 'Nuzky', licence: 'GPL-3.0-or-later', url: 'https://github.com/nuzkyapp/nuzky' }, [path.join(root, 'LICENSE')])] },
  {
    title: 'Video, sound and speech',
    items: [
      fromFiles({ name: 'FFmpeg', version: ffmpeg.version, licence: 'LGPL-2.1-or-later', url: 'https://ffmpeg.org' }, [ffmpeg.licence]),
      fromFiles({ name: 'LAME', version: lameVersion, licence: 'LGPL-2.0-or-later', url: 'https://lame.sourceforge.io' }, [ffmpeg.lame]),
      fromFiles({ name: 'whisper.cpp', licence: 'MIT', url: 'https://github.com/ggml-org/whisper.cpp' }, [path.join(whisper, 'LICENSE')]),
      fromFiles({ name: 'ONNX Runtime', version: ORT_VERSION, licence: 'MIT', url: 'https://github.com/microsoft/onnxruntime' }, [
        path.join(ort, 'LICENSE'),
        path.join(ort, 'ThirdPartyNotices.txt'),
      ]),
    ],
  },
  {
    title: 'Fonts, pictures and sounds',
    items: [
      ...fonts,
      fromFiles({ name: 'JetBrains Mono', licence: 'OFL-1.1' }, [path.join(mobile, 'node_modules/@expo-google-fonts/jetbrains-mono/LICENSE_FONT')]),
      fromFiles({ name: 'Emoji and stickers', licence: 'Apache-2.0, CC0-1.0 and Unicode-3.0' }, stickers.map((name) => assets('stickers', name))),
      fromFiles({ name: 'Sample video', licence: 'CC-BY-3.0', url: 'https://www.youtube.com/watch?v=SfmKRW_bSHI' }, [
        assets('sample', 'ATTRIBUTION.txt'),
        assets('sample', 'CC-BY-3.0.txt'),
      ]),
      fromFiles({ name: 'Voices of Read aloud', licence: 'Apache-2.0, CC0-1.0 and CC-BY-4.0' }, [assets('voices', 'CREDITS.txt')]),
      fromFiles({ name: 'Songs and sound effects', licence: 'CC0-1.0' }, [assets('sounds', 'CC0-1.0.txt')]),
      fromFiles({ name: 'Simple Icons', licence: 'CC0-1.0', url: 'https://simpleicons.org' }, [assets('sounds', 'CC0-1.0.txt')]),
    ],
  },
  { title: 'System libraries', items: native.map((about) => fromFiles(about, [path.join(root, 'scripts/mobile-licences', about.file)])) },
  {
    title: 'JavaScript packages',
    items: packages().map((p) =>
      fromFiles({ name: p.name, version: p.version, licence: p.license ?? 'See the text', url: `https://www.npmjs.com/package/${p.name}` }, licenceFiles(p.dir)),
    ),
  },
  {
    title: 'Rust crates',
    items: rust.map((c) =>
      fromFiles(
        { name: c.name, version: c.version, licence: c.license ?? 'See the text', url: repository(c.repository) },
        licenceFiles(path.dirname(c.manifest_path)),
      ),
    ),
  },
];

const out = path.join(mobile, 'src/licences.json');
writeFileSync(out, `${JSON.stringify({ groups, texts }, null, 1)}\n`);
const bare = groups.flatMap((group) => group.items).filter((item) => item.texts.length === 0);
console.log(`${path.relative(root, out)}: ${groups.map((g) => `${g.items.length} ${g.title ?? 'Nuzky'}`).join(', ')}; ${bare.length} without a text of their own`);
