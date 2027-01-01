#!/usr/bin/env node
// Builds nuzky-speaker, the program that speaks with the natural voices and a person's own (packaging/speaker/speaker.cpp),
// into the build dependencies directory: audio.cpp at a pinned commit with packaging/speaker/audio.cpp.patch, only the
// models Nuzky has, on Metal on a Mac, elsewhere on Vulkan and the processor. Prints its path. Debug builds find it there;
// scripts/build-bundles.mjs puts it in the installers. Without the network, as in Flatpak's build, it takes the sources
// from the folders SOURCES names in the build dependencies directory.
import { execFileSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { copyFileSync, cpSync, existsSync, mkdirSync, mkdtempSync, readFileSync, renameSync, rmSync } from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { depsDir } from './fetch-onnxruntime.mjs';

const SOURCE = 'https://github.com/0xShug0/audio.cpp';
// The commit of 23 December 2026, Apache-2.0. A commit names all of its files, so it needs no checksum beside it.
const COMMIT = 'bde268ec051c597053e79d84ebec3dfe9e470e0d';
// What ggml's Vulkan backend is compiled with, which no Ubuntu package it could come from is new enough for; MIT.
const SPIRV_SOURCE = 'https://github.com/KhronosGroup/SPIRV-Headers';
const SPIRV_COMMIT = 'fb1379425b16e58dcbdda7be0f8604a7f5cdce78';
const SOURCES = { [SOURCE]: [COMMIT, 'audio.cpp-source'], [SPIRV_SOURCE]: [SPIRV_COMMIT, 'spirv-headers-source'] };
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

const MAC = process.platform === 'darwin';
const WINDOWS = process.platform === 'win32';
const PROGRAM = WINDOWS ? 'nuzky-speaker.exe' : 'nuzky-speaker';

/** What CMake is told off the Mac: one program that carries its C++ library and needs no Vulkan loader to start. */
const settings = (spirv) => ({
  CMAKE_BUILD_TYPE: 'Release',
  CMAKE_CXX_FLAGS: WINDOWS ? `/I"${spirv}/include" /EHsc` : `-I"${spirv}/include"`,
  ...(WINDOWS ? { CMAKE_MSVC_RUNTIME_LIBRARY: 'MultiThreaded', CMAKE_POLICY_DEFAULT_CMP0091: 'NEW' }
    : { CMAKE_EXE_LINKER_FLAGS: '-static-libstdc++ -static-libgcc -Wl,--as-needed' }),
  ENGINE_ENABLE_VULKAN: 'ON',
  ENGINE_ENABLE_CUDA: 'OFF',
  ENGINE_ENABLE_OPENMP: 'OFF',
  GGML_OPENMP: 'OFF',
  ENGINE_ENABLE_NATIVE_CPU: 'OFF',
  // Without these a person's own voice would read many times slower than it speaks. natural.rs asks the processor first.
  ...Object.fromEntries(['AVX', 'AVX2', 'BMI2', 'FMA', 'F16C'].map((set) => [`GGML_${set}`, 'ON'])),
  AUDIOCPP_DEPLOYMENT_BUILD: 'ON',
  AUDIOCPP_MODEL_SET: 'custom',
  AUDIOCPP_MODELS: MODELS,
});

/** The program and its licences, built when what is there comes from other sources. */
export function buildSpeaker() {
  const arch = MAC ? 'arm64' : 'x64';
  if (process.arch !== arch) throw new Error(`nuzky-speaker is built for ${arch} only on this system.`);
  const [code, loader, patch] = ['speaker.cpp', 'vulkan_loader.cpp', 'audio.cpp.patch'].map((name) => path.join(OURS, name));
  const made = createHash('sha256').update(COMMIT).update(MODELS);
  for (const file of [code, loader, patch, fileURLToPath(import.meta.url)]) made.update(readFileSync(file));
  // Keep the name in step with crates/vision/src/speak/natural.rs, which reads the one built last.
  const folder = path.join(depsDir(), 'speaker');
  const built = {
    program: path.join(folder, PROGRAM),
    notices: Object.values(NOTICES).map((name) => path.join(folder, 'licenses', name)),
    source: `${SOURCE}/tree/${COMMIT}`,
  };
  const stamp = path.join(folder, `${made.digest('hex')}.stamp`);
  if ([built.program, stamp, ...built.notices].every(existsSync)) return built;

  mkdirSync(depsDir(), { recursive: true });
  const work = mkdtempSync(path.join(depsDir(), 'speaker-build-'));
  const run = (cmd, args, cwd = work) => execFileSync(cmd, args, { cwd, stdio: ['ignore', 2, 2] });
  const source = (url, to) => {
    const [commit, kept] = SOURCES[url];
    mkdirSync(to, { recursive: true });
    if (existsSync(path.join(depsDir(), kept))) {
      cpSync(path.join(depsDir(), kept), to, { recursive: true });
      return;
    }
    run('git', ['init', '-q'], to);
    run('git', ['config', 'core.autocrlf', 'false'], to);
    run('git', ['fetch', '-q', '--depth', '1', url, commit], to);
    run('git', ['checkout', '-q', 'FETCH_HEAD'], to);
  };
  try {
    source(SOURCE, work);
    run('git', ['apply', patch]);
    for (const file of [code, loader]) copyFileSync(file, path.join(work, 'app', path.basename(file)));
    if (MAC) {
      run('bash', ['scripts/build_metal.sh', '--build-dir', path.join(work, 'build'), '--build-type', 'Release', '--model-set', 'custom',
        '--models', MODELS, '--deployment-build', '--native-cpu', 'OFF', '--deployment-target', '15.0', '--archs', 'arm64', '--target', 'nuzky-speaker']);
    } else {
      const spirv = path.join(work, 'spirv-headers');
      source(SPIRV_SOURCE, spirv);
      const defined = Object.entries(settings(spirv.replaceAll('\\', '/'))).map(([name, value]) => `-D${name}=${value}`);
      run('cmake', ['-S', '.', '-B', 'build', ...defined]);
      run('cmake', ['--build', 'build', '--config', 'Release', '--target', 'nuzky-speaker', '--parallel', `${process.env.NUZKY_JOBS ?? os.availableParallelism()}`]);
    }
    const ready = path.join(work, 'ready');
    mkdirSync(path.join(ready, 'licenses'), { recursive: true });
    const made = [path.join('bin', PROGRAM), path.join('bin', 'Release', PROGRAM)].map((file) => path.join(work, 'build', file)).find(existsSync);
    copyFileSync(made, path.join(ready, PROGRAM));
    if (!WINDOWS) run('strip', MAC ? ['-x', path.join(ready, PROGRAM)] : ['--strip-unneeded', path.join(ready, PROGRAM)]);
    if (MAC) run('codesign', ['--force', '--sign', '-', path.join(ready, PROGRAM)]);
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
