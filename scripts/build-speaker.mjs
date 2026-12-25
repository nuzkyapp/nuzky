#!/usr/bin/env node
// Builds nuzky-speaker, the program that speaks with the natural voices (packaging/speaker/speaker.cpp), into the build
// dependencies directory: audio.cpp at a pinned commit with packaging/speaker/audio.cpp.patch, only the models Nuzky
// has, on Metal. Prints its path. Debug builds find it there; scripts/build-bundles.mjs puts it in the Mac app. Only
// for Apple Silicon so far, as the voices were tried on nothing else (docs/research/2026-12-23-natural-voices.md).
import { execFileSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { copyFileSync, existsSync, mkdirSync, mkdtempSync, readFileSync, renameSync, rmSync } from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { depsDir } from './fetch-onnxruntime.mjs';

const SOURCE = 'https://github.com/0xShug0/audio.cpp';
// The commit of 23 December 2026, Apache-2.0. A commit names all of its files, so it needs no checksum beside it.
const COMMIT = 'bde268ec051c597053e79d84ebec3dfe9e470e0d';
const MODELS = 'moss_tts_local;ming3_tts';
const OURS = path.join(path.dirname(fileURLToPath(import.meta.url)), '..', 'packaging', 'speaker');
const NOTICES = {
  LICENSE: 'audio.cpp.txt',
  // Also the licence of external/llama_tokenizer, which comes from llama.cpp by the same authors.
  'external/ggml/LICENSE': 'ggml.txt',
  'external/cJSON/LICENSE': 'cJSON.txt',
  'external/libyaml/License': 'libyaml.txt',
  'external/sentencepiece/LICENSE': 'sentencepiece.txt',
  'external/utf8proc/LICENSE.md': 'utf8proc.txt',
};

export const speakerRuns = () => process.platform === 'darwin' && process.arch === 'arm64';

/** The program and its licences, built when what is there comes from other sources. */
export function buildSpeaker() {
  if (!speakerRuns()) throw new Error('nuzky-speaker is built on Apple Silicon only.');
  const [code, patch] = ['speaker.cpp', 'audio.cpp.patch'].map((name) => path.join(OURS, name));
  const made = createHash('sha256').update(COMMIT).update(MODELS).update(readFileSync(code)).update(readFileSync(patch)).digest('hex');
  // Keep the name in step with crates/vision/src/speak/natural.rs, which reads the one built last.
  const folder = path.join(depsDir(), 'speaker');
  const built = {
    program: path.join(folder, 'nuzky-speaker'),
    notices: Object.values(NOTICES).map((name) => path.join(folder, 'licenses', name)),
    source: `${SOURCE}/tree/${COMMIT}`,
  };
  const stamp = path.join(folder, `${made}.stamp`);
  if ([built.program, stamp, ...built.notices].every(existsSync)) return built;

  mkdirSync(depsDir(), { recursive: true });
  const work = mkdtempSync(path.join(depsDir(), 'speaker-build-'));
  const run = (cmd, args) => execFileSync(cmd, args, { cwd: work, stdio: ['ignore', 2, 2] });
  try {
    run('git', ['init', '-q']);
    run('git', ['fetch', '-q', '--depth', '1', SOURCE, COMMIT]);
    run('git', ['checkout', '-q', 'FETCH_HEAD']);
    run('git', ['apply', patch]);
    copyFileSync(code, path.join(work, 'app', 'speaker.cpp'));
    run('bash', ['scripts/build_metal.sh', '--build-dir', path.join(work, 'build'), '--build-type', 'Release', '--model-set', 'custom',
      '--models', MODELS, '--deployment-build', '--native-cpu', 'OFF', '--deployment-target', '15.0', '--archs', 'arm64', '--target', 'nuzky-speaker']);
    const ready = path.join(work, 'ready');
    mkdirSync(path.join(ready, 'licenses'), { recursive: true });
    copyFileSync(path.join(work, 'build', 'bin', 'nuzky-speaker'), path.join(ready, 'nuzky-speaker'));
    run('strip', ['-x', path.join(ready, 'nuzky-speaker')]);
    run('codesign', ['--force', '--sign', '-', path.join(ready, 'nuzky-speaker')]);
    for (const [from, to] of Object.entries(NOTICES)) copyFileSync(path.join(work, from), path.join(ready, 'licenses', to));
    copyFileSync(patch, path.join(ready, path.basename(stamp)));
    rmSync(folder, { recursive: true, force: true });
    renameSync(ready, folder);
  } finally {
    rmSync(work, { recursive: true, force: true });
  }
  return built;
}

if (process.argv[1] === fileURLToPath(import.meta.url)) console.log(buildSpeaker().program);
