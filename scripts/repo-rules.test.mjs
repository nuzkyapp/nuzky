import test from 'node:test';
import assert from 'node:assert/strict';
import { readdirSync, readFileSync } from 'node:fs';
import path from 'node:path';

const root = path.join(import.meta.dirname, '..');
const read = (file) => readFileSync(path.join(root, file), 'utf8');

function files(dir, extension) {
  return readdirSync(path.join(root, dir), { recursive: true, withFileTypes: true })
    .filter((entry) => entry.isFile() && entry.name.endsWith(extension))
    .map((entry) => path.relative(root, path.join(entry.parentPath, entry.name)).split(path.sep).join('/'));
}

const rustSources = ['crates', 'src-tauri/src']
  .flatMap((dir) => files(dir, '.rs'))
  .filter((file) => !file.includes('/tests/') && !file.endsWith('/tests.rs') && !file.startsWith('crates/cli/tests'));

// Clippy keeps test modules last in a file (items_after_test_module), so the code before the first is what ships.
const shipped = (file) => read(file).split(/#\[cfg\(test\)\]\s*(?:pub(?:\(crate\))? )?mod \w+\s*\{/)[0];

const NETWORK = /\b(ureq|reqwest|tungstenite)::|\b(TcpStream|TcpListener|UdpSocket)::/;

// Each file that may reach the network, and what it may reach. A new one is the maintainer's decision.
const REACHES_NETWORK = {
  'crates/account/src/lib.rs': "account.nuzky.app, from the computer and the phone: sign-in, token renewal, sync of EDIT.md and caption styles, their history, and the devices signed in: each one's name, kind and key fingerprint and a computer's addresses in private networks",
  'crates/account/src/link.rs': 'account.nuzky.app: the ways to sign in, and the one-time code a computer shows to sign a phone in',
  'crates/account/src/teams.rs': "account.nuzky.app, from the computer and the phone, for an account in a team: the team's name and people, the invited email addresses, the rules and settings of its style, the names and files of the images, sounds, fonts, LUTs and templates and the links of the songs somebody shared with it, and reports of its content; never a video",
  'crates/account/src/picture.rs': 'googleusercontent.com, from the computer and the phone: the profile picture of the Google account signed in with, once and again when the account server names another one',
  'crates/agent/src/anthropic.rs': "api.anthropic.com and openrouter.ai: the phone's AI panel on the user's own API key for one of them, the key check and the AI's answers",
  'crates/agent/src/openrouter.rs': "openrouter.ai: the description of a sound the user or the phone's AI has made on the user's own API key, and the sound",
  'crates/agent/src/chatgpt.rs': 'api.openai.com: the AI panel ChatGPT model list and answers',
  'crates/chatgpt/src/lib.rs': 'auth.openai.com: Sign in with ChatGPT and token renewal',
  'crates/chatgpt/src/oauth.rs': 'auth.openai.com tokens, revocation and signing keys',
  'crates/core/src/nearby/computer.rs': "a listener for the phones of the same account, which prove a key the account names",
  'crates/core/src/nearby/wire.rs': "the person's own computer or phone on their network, over TLS with both keys pinned: projects and their media",
  'crates/core/src/telemetry.rs': 'account.nuzky.app, from the computer and the phone: only what the user ticked in Help improve Nuzky, a crash report they send and, on the phone, an AI answer they report',
  'crates/elevenlabs/src/request.rs': "api.elevenlabs.io on the user's own API key: the key check and credits, the voices, the descriptions of sounds and music, the text to read aloud and the dub from the signed addresses it answers",
  'crates/elevenlabs/src/upload.rs': "api.elevenlabs.io on the user's own API key: the speech of the timeline they have dubbed, and the sound of the files they have transcribed there",
  'crates/mcp/src/model_download.rs': 'models from pinned addresses, checked by SHA-256',
  'crates/mcp/src/plugin_gallery.rs': 'raw.githubusercontent.com/nuzkyapp/nuzky-plugins, once the user opens the Gallery, asks for its looks in a tab, for an effect a project lacks, through an agent or with nuzky gallery, or installs one',
  'crates/mcp/src/plugin_system.rs': 'whatever a full-access plugin the user allowed asks for',
  'crates/mcp/src/sounds.rs': 'Openverse or Freesound search and the chosen sound, over https, and the file of a sound ChatGPT made, from oaiusercontent.com',
  'crates/mcp/src/web_image.rs': 'the one public https picture an agent names, at most 20 MB',
  'crates/mcp/src/youtube.rs': 'github.com yt-dlp releases, when the user downloads or updates yt-dlp',
  'crates/oauth/src/lib.rs': 'the token and revoke addresses of the sign-in it serves',
  'crates/oauth/src/listener.rs': 'a loopback listener for browser sign-in redirects',
  'src-tauri/src/preview_server.rs': 'a loopback WebSocket that sends preview frames to the app window, with a secret and an origin check',
  'src-tauri/src/remote.rs': 'Edit from your phone, on the private-network address while the user has it on',
  'src-tauri/src/updates.rs': 'the version file and signed packages of github.com releases',
};

test('only the files listed here reach the network', () => {
  const found = rustSources.filter((file) => NETWORK.test(shipped(file)));
  const added = found.filter((file) => !(file in REACHES_NETWORK));
  const gone = Object.keys(REACHES_NETWORK).filter((file) => !found.includes(file));
  assert.deepEqual(added, [], `${added.join(', ')} reaches the network. Nuzky talks only to the places in REACHES_NETWORK; a new one, or new data sent to one, is the maintainer's decision. Add the file there with what it reaches once they agree.`);
  assert.deepEqual(gone, [], `${gone.join(', ')} no longer reaches the network: remove it from REACHES_NETWORK.`);
});

test('every error code the app reads is one the Rust side still sends', () => {
  const rust = rustSources.map(shipped).join('\n');
  const codes = new Map();
  for (const file of files('src', '.ts').concat(files('src', '.tsx'))) {
    for (const [, code] of read(file).matchAll(/\.(?:startsWith|includes)\(\s*["'`]([A-Z][A-Z0-9]*_?[A-Z0-9_]*)/g)) {
      if (code.length >= 4) codes.set(code, file);
    }
  }
  assert.ok(codes.size > 20, `found only ${codes.size} codes; the pattern no longer matches how the app reads errors`);
  const missing = [...codes].filter(([code]) => !new RegExp(`["\\s]${code}`).test(rust)).map(([code, file]) => `${code} (${file})`);
  assert.deepEqual(missing, [], `the app reads error codes that no Rust code sends any more: ${missing.join(', ')}. Rename them in the app too.`);
});

test('every error code the phone has words for is one the Rust side still sends', () => {
  const rust = rustSources.map(shipped).join('\n');
  const words = read('mobile/src/errors.ts') + read('src/lib/errorWords.ts');
  const codes = [...words.matchAll(/^  ([A-Z][A-Z_]{3,}):|"([A-Z][A-Z_]{3,})"/gm)].map(([, code, asItIs]) => code ?? asItIs);
  assert.ok(codes.length > 40, `found only ${codes.length} codes; the pattern no longer matches mobile/src/errors.ts and src/lib/errorWords.ts`);
  const missing = codes.filter((code) => !new RegExp(`["\\s]${code}\\b`).test(rust));
  assert.deepEqual(missing, [], `mobile/src/errors.ts or src/lib/errorWords.ts explains error codes that no Rust code sends any more: ${missing.join(', ')}`);
});

test('no effect returns what a scroll call gives back', () => {
  const found = files('src', '.tsx')
    .concat(files('src', '.ts'))
    .flatMap((file) => [...read(file).matchAll(/use(?:Layout)?Effect\(\s*\(\)\s*=>\s*(?![{\s]|\(\)\s*=>)[^\n]*?\.scroll(?:IntoView|To|By)?\(/g)].map(() => file));
  assert.deepEqual(found, [], `${found.join(', ')}: WebView2 on Windows returns a Promise from scrollIntoView, scrollTo and scrollBy, React calls it as the effect's cleanup and the window stops drawing. Put the call in braces.`);
});

test('every MCP tool is in the agent guide and in a test of the real binary', () => {
  const tools = [...read('crates/mcp/src/lib.rs').matchAll(/tool::<[^>]+>\(\s*"([a-z_]+)"/g)].map(([, name]) => name);
  assert.ok(tools.length > 40, `found only ${tools.length} tools; the pattern no longer matches crates/mcp/src/lib.rs`);
  const guide = read('skills/nuzky-edit/SKILL.md');
  const stdio = files('crates/cli/tests', '.rs').map(read).join('\n');
  const unguided = tools.filter((tool) => tool !== 'get_guide' && !guide.includes(tool));
  const untested = tools.filter((tool) => !stdio.includes(`"${tool}"`));
  assert.deepEqual(unguided, [], `skills/nuzky-edit/SKILL.md does not mention ${unguided.join(', ')}, so agents do not learn when to use it`);
  assert.deepEqual(untested, [], `no test in crates/cli/tests calls ${untested.join(', ')} through the real nuzky binary`);
});

test('the phone app and its engine have the same version', () => {
  const app = JSON.parse(read('mobile/app.json')).expo.version;
  const engine = read('crates/mobile/Cargo.toml').match(/^version = "([^"]+)"/m)?.[1];
  // The stores take only numbers and dots.
  assert.match(app, /^\d+\.\d+\.\d+$/, `mobile/app.json says ${app}: the stores take only three numbers`);
  assert.equal(engine, app, `mobile/app.json says ${app} and crates/mobile/Cargo.toml ${engine}: the stores show the first, Settings and bug reports on the phone the second`);
});

// Programs that are not started for the user: Nuzky itself and the system's own tools on macOS and Windows.
const OWN_PROGRAMS = {
  'crates/launcher/src/main.rs': 'nuzky-app.exe, on Windows only',
  'crates/agent/src/discover.rs': 'taskkill on Windows',
  'crates/agent/src/flatpak.rs': 'flatpak-spawn, which gives a program outside the Flatpak the environment there',
  'crates/agent/src/user_env.rs': 'user_command itself',
  'crates/core/src/sync.rs': 'scutil on macOS',
  'crates/mcp/src/plugins.rs': "Nuzky's own plugin sandbox, which needs the libraries Nuzky was started with",
  'crates/mcp/src/youtube.rs': 'ditto on macOS and taskkill on Windows',
  'crates/preview/examples/preview_stacks.rs': 'ffmpeg, for the media of a benchmark no package has',
  'crates/vision/src/speak/natural.rs': "nuzky-speaker, Nuzky's own program for the natural voices, which carries its libraries",
  'src-tauri/src/chatgpt.rs': "the UI flows' stand-in browser in debug builds",
  'src-tauri/src/screen.rs': 'screencapture and open on macOS',
  'src-tauri/src/system_libva.rs': 'Nuzky itself once more, which needs the libraries it was started with',
  'src-tauri/src/voiceover.rs': 'open on macOS',
};

test("every program Nuzky starts gets the user's environment, not the AppImage's", () => {
  const starts = rustSources.filter((file) => /\bCommand::new\(/.test(shipped(file)));
  const added = starts.filter((file) => !(file in OWN_PROGRAMS));
  assert.deepEqual(added, [], `${added.join(', ')} starts a program with Command::new. From an AppImage it would get the AppImage's Python, libraries and GTK: use nuzky_agent::user_command, or list the file in OWN_PROGRAMS with the program of Nuzky's own it starts.`);
  assert.deepEqual(Object.keys(OWN_PROGRAMS).filter((file) => !starts.includes(file)), [], 'no longer starts a program: remove it from OWN_PROGRAMS');
});

test('the Flatpak builds nuzky-speaker from the sources its build script pins', () => {
  const script = readFileSync(path.join(root, 'scripts/build-speaker.mjs'), 'utf8');
  const manifest = readFileSync(path.join(root, 'packaging/flatpak/app.nuzky.Nuzky.yml'), 'utf8');
  const pinned = [...script.matchAll(/COMMIT = '([0-9a-f]{40})'/g)].map((m) => m[1]);
  assert.equal(pinned.length, 2);
  for (const commit of pinned) assert.ok(manifest.includes(`commit: ${commit}`), `packaging/flatpak/app.nuzky.Nuzky.yml does not have ${commit} of scripts/build-speaker.mjs`);
});
