#!/usr/bin/env node
import { execFileSync } from 'node:child_process';
import { copyFileSync, existsSync, mkdirSync, readdirSync, readFileSync, rmSync, statSync, writeFileSync } from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { COMMIT as ORT_COMMIT, VERSION as ORT_VERSION, fetchOnnxRuntime } from './fetch-onnxruntime.mjs';
import { createDmg } from './macos-signing.mjs';

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
process.chdir(root);
const target = path.resolve(process.env.CARGO_TARGET_DIR || 'target');
const bundle = path.join(target, 'release', 'bundle');
mkdirSync(bundle, { recursive: true });
const run = (cmd, args) => execFileSync(cmd, args, { stdio: 'inherit' });
const output = (cmd, args) => execFileSync(cmd, args, { encoding: 'utf8' }).trim();
const hasCommand = (cmd) => {
  try {
    execFileSync('sh', ['-c', `command -v ${cmd}`], { stdio: 'ignore' });
    return true;
  } catch {
    return false;
  }
};
const { version } = JSON.parse(readFileSync('src-tauri/tauri.conf.json', 'utf8'));
const config = { bundle: {} };
let bundles;
let ffmpegSource;
// ONNX Runtime ships beside the app and is opened only when covers run (crates/vision/src/runtime.rs).
const ort = await fetchOnnxRuntime();
// The emoji and stickers (assets/stickers), the CC BY sample video (assets/sample) and the fonts (assets/fonts) are
// built into the binary; their licences, and the sample's attribution, go with it, and so do the credits of the voices
// Read aloud downloads (assets/voices).
const notices = Object.fromEntries([
  ...ort.notices.map((n) => [n, `licenses/onnxruntime/${path.basename(n)}`]),
  ...['stickers', 'sample', 'voices'].flatMap((dir) => readdirSync(`assets/${dir}`).filter((n) => n.endsWith('.txt'))
    .map((n) => [path.join(root, 'assets', dir, n), `licenses/${dir}/${n}`])),
  ...readdirSync('assets/fonts', { withFileTypes: true }).filter((d) => d.isDirectory())
    .map((d) => [path.join(root, 'assets', 'fonts', d.name, 'OFL.txt'), `licenses/fonts/${d.name}/OFL.txt`]),
]);

// A Linux host that is not Debian or Ubuntu but has rpm, such as Mageia 10, builds an .rpm against its own FFmpeg
// instead. Its own dpkg, if installed, knows none of its libraries.
const debianLike = () => {
  try {
    const release = readFileSync('/etc/os-release', 'utf8');
    const ids = [...release.matchAll(/^(?:ID|ID_LIKE)="?([^"\n]*)"?$/gm)].flatMap((m) => m[1].split(' '));
    return ids.some((id) => id === 'debian' || id === 'ubuntu');
  } catch {
    return true;
  }
};
const rpmHost = process.platform === 'linux' && !debianLike() && hasCommand('rpm');

switch (process.platform) {
  case 'linux': {
    if (rpmHost) {
      // `node scripts/build-bundles.mjs appimage` builds a local AppImage instead (docs/BUILDING.md).
      bundles = process.argv[2] === 'appimage' ? 'appimage' : 'rpm';
      if (bundles === 'appimage') process.env.APPIMAGE_EXTRACT_AND_RUN = '1';
      // Requirements by SONAME, which rpm-based distributions provide whatever their packages are called, so the
      // package installs only where the FFmpeg it was linked against is present. Tauri adds WebKitGTK and GTK itself.
      const sonames = ['libasound.so.2', 'libvulkan.so.1'];
      const ffmpegLibs = ['libavcodec', 'libavformat', 'libavutil', 'libswscale', 'libswresample'];
      for (const lib of ffmpegLibs) {
        sonames.push(`${lib}.so.${output('pkg-config', ['--modversion', lib]).split('.')[0]}`);
      }
      config.bundle.linux = { rpm: { depends: sonames.map((name) => `${name}()(64bit)`) } };
      const libdir = output('pkg-config', ['--variable=libdir', 'libavcodec']);
      const avcodec = path.join(libdir, sonames.find((name) => name.startsWith('libavcodec')));
      const system = `${output('rpm', ['-qf', avcodec])} from ${output('rpm', ['-qf', '--qf', '%{SOURCERPM}', avcodec])}`;
      ffmpegSource = bundles === 'rpm' ? `The .rpm bundles no FFmpeg; it uses the system's, here ${system}.` : `FFmpeg in the AppImage: ${system}.`;
      // Resources land in usr/lib/Nuzky, where the app looks.
      config.bundle.resources = { [ort.library]: path.basename(ort.library), ...notices };
      break;
    }
    bundles = 'appimage,deb';
    const dependencies = ['libwebkit2gtk-4.1-0', 'libgtk-3-0t64', 'libasound2t64'];
    for (const lib of ['libavcodec', 'libavformat', 'libavutil', 'libswscale', 'libswresample']) {
      dependencies.push(lib + output('pkg-config', ['--modversion', lib]).split('.')[0]);
    }
    config.bundle.linux = { deb: { depends: dependencies, section: 'video' } };
    const avcodec = dependencies.find((name) => name.startsWith('libavcodec'));
    const [source, sourceVersion] = output('dpkg-query', ['-W', '-f=${source:Package} ${source:Version}', avcodec]).split(' ');
    ffmpegSource = `FFmpeg in the AppImage: Ubuntu's ${source} ${sourceVersion}, source https://launchpad.net/ubuntu/+source/${source}/${sourceVersion} (apt-get source ${source}=${sourceVersion}). The .deb uses the system's.`;
    // Resources land in usr/lib/Nuzky in both the AppImage and the deb, where the app looks.
    config.bundle.resources = { [ort.library]: path.basename(ort.library), ...notices };
    // Allow the bundler's own AppImages to run on hosts without mounted FUSE.
    process.env.APPIMAGE_EXTRACT_AND_RUN = '1';
    break;
  }
  case 'darwin':
    if (process.arch !== 'arm64') throw new Error('Use an Apple Silicon host.');
    bundles = 'app';
    // The library itself goes to Contents/Frameworks through bundle-macos-libs.py below.
    config.bundle.resources = notices;
    break;
  case 'win32': {
    bundles = 'nsis';
    const ffmpeg = process.env.FFMPEG_DIR;
    const tag = process.env.FFMPEG_BTBN_TAG;
    if (!ffmpeg || !tag) throw new Error('Run scripts/setup-windows-deps.ps1 in this terminal first.');
    const [, commit] = path.basename(ffmpeg).match(/-g([0-9a-f]+)-/);
    ffmpegSource = `FFmpeg ${path.basename(ffmpeg)} from https://github.com/BtbN/FFmpeg-Builds/releases/tag/${tag}: FFmpeg commit https://github.com/FFmpeg/FFmpeg/commit/${commit}, built by https://github.com/BtbN/FFmpeg-Builds/tree/${tag}, whose scripts pin the source of every library in it.`;
    const dlls = readdirSync(path.join(ffmpeg, 'bin')).filter(name => name.endsWith('.dll'));
    if (!dlls.some(name => name.startsWith('avcodec-'))) throw new Error('FFmpeg DLLs missing.');
    config.bundle.resources = Object.fromEntries(dlls.map(name => [path.join(ffmpeg, 'bin', name), name]));
    Object.assign(config.bundle.resources, { [ort.library]: path.basename(ort.library) }, notices);
    for (const name of ['LICENSE.txt', 'LICENSE', 'README.txt']) {
      if (existsSync(path.join(ffmpeg, name))) config.bundle.resources[path.join(ffmpeg, name)] = `licenses/ffmpeg/${name}`;
    }
    // Tauri drops the drive letter from an absolute resource path, and GitHub's runner keeps these files on C:
    // and the checkout on D:. Copied beside the build, they are named relative to src-tauri instead.
    const stage = path.join(target, 'bundle-resources');
    rmSync(stage, { recursive: true, force: true });
    config.bundle.resources = Object.fromEntries(Object.entries(config.bundle.resources).map(([from, to]) => {
      const copy = path.join(stage, to);
      mkdirSync(path.dirname(copy), { recursive: true });
      copyFileSync(from, copy);
      return [path.relative('src-tauri', copy), to];
    }));
    break;
  }
  default: throw new Error(`Unsupported platform: ${process.platform}`);
}
const configPath = path.join(target, 'bundle-config.json');
const tauri = (...args) => {
  writeFileSync(configPath, JSON.stringify(config, null, 2));
  // Call the installed CLI with Node to avoid Windows .cmd quoting/shell differences.
  run(process.execPath, ['node_modules/@tauri-apps/cli/tauri.js', ...args, '--config', configPath,
    ...(args[0] === 'build' ? ['--', '--locked'] : [])]);
};
if (process.platform === 'darwin') {
  tauri('build', '--bundles', bundles);
} else {
  // whisper.cpp and ggml are shared libraries here, which whisper-rs-sys installs in its build directory
  // (crates/analysis/src/ggml.rs), so the bundles are made once the app is built, from the newest such directory
  // with the app's Vulkan backend.
  tauri('build', '--no-bundle');
  const whisper = process.platform === 'win32' ? 'whisper.dll' : 'libwhisper.so.1';
  const vulkan = process.platform === 'win32' ? 'ggml-vulkan.dll' : 'libggml-vulkan.so';
  const found = readdirSync(path.join(target, 'release'), { recursive: true })
    .filter((file) => path.basename(file) === whisper && path.basename(path.dirname(file)) === 'lib'
      && file.split(path.sep).some((part) => part.startsWith('whisper-rs-sys'))
      && existsSync(path.join(target, 'release', path.dirname(file), vulkan)))
    .map((file) => path.join(target, 'release', file))
    .sort((a, b) => statSync(b).mtimeMs - statSync(a).mtimeMs);
  if (!found.length) throw new Error(`No ${whisper} in ${path.join(target, 'release')}`);
  const ggml = path.dirname(found[0]);
  // scripts/verify-linux-bundle.sh checks these libraries.
  writeFileSync(path.join(target, 'release', 'nuzky-ggml-dir.txt'), ggml);
  const libraries = readdirSync(ggml).filter((name) => process.platform === 'win32'
    ? name.endsWith('.dll')
    : /^lib(whisper|ggml|ggml-base)\.so\.\d+$/.test(name) || /^libggml-(?!base\.)[\w-]+\.so$/.test(name));
  for (const kind of ['whisper', 'ggml-base', 'ggml-cpu-x64', 'ggml-vulkan']) {
    if (!libraries.some((name) => name.replace(/^lib/, '').startsWith(`${kind}.`))) throw new Error(`${kind} missing from ${ggml}`);
  }
  // Copied as files, not the links CMake installs, and named relative to src-tauri for the reason given above.
  const stage = path.join(target, 'bundle-ggml');
  rmSync(stage, { recursive: true, force: true });
  mkdirSync(stage, { recursive: true });
  for (const [from, to] of [...libraries.map((name) => [path.join(ggml, name), name]),
    [path.join(ggml, '..', 'whisper.cpp', 'LICENSE'), 'licenses/whisper.cpp/LICENSE']]) {
    const copy = path.join(stage, to);
    mkdirSync(path.dirname(copy), { recursive: true });
    copyFileSync(from, copy);
    config.bundle.resources[path.relative('src-tauri', copy)] = to;
  }
  tauri('bundle', '--bundles', bundles);
}

if (process.platform === 'darwin') {
  const app = path.join(bundle, 'macos', 'Nuzky.app');
  run('python3', ['scripts/bundle-macos-libs.py', app, ort.library]);
  execFileSync('tar', ['--no-mac-metadata', '-czf', path.join(bundle, 'macos', `Nuzky_${version}_aarch64.app.tar.gz`), '-C', path.dirname(app), 'Nuzky.app'], { stdio: 'inherit', env: { ...process.env, COPYFILE_DISABLE: '1' } });
  // It lists where each copied library came from, so it names the exact Homebrew FFmpeg.
  const libs = readFileSync(path.join(app, 'Contents/Resources/bundled-libraries.txt'), 'utf8');
  const [, formula, cellar] = libs.match(/\/Cellar\/([^/]+)\/([^/]+)\/lib\/libavcodec\./);
  ffmpegSource = `FFmpeg from Homebrew's ${formula} ${cellar}, source https://ffmpeg.org/releases/ffmpeg-${cellar.replace(/_\d+$/, '')}.tar.xz. Bundled libraries:\n${libs.trim()}`;
  createDmg(app, path.join(bundle, 'dmg', `Nuzky_${version}_aarch64.dmg`), target);
}
const info = [
  `Nuzky ${version}, commit ${output('git', ['rev-parse', 'HEAD'])}; its source is the Source code archive of the v${version} release`,
  `Platform: ${process.platform} ${process.arch}`,
  output('rustc', ['--version']),
  output('ffmpeg', ['-version']),
  ffmpegSource,
  `ONNX Runtime ${ORT_VERSION} from ${ort.url} (SHA-256 ${ort.sha256}), source https://github.com/microsoft/onnxruntime/tree/${ORT_COMMIT} with the dependencies its cmake/deps.txt pins.`,
  'The rest of the corresponding source is collected by hand: docs/BUILDING.md, Redistribution.',
];
if (process.platform === 'darwin') {
  // sign-macos.mjs rewrites this line when it signs with the Developer ID.
  info.push('macOS signature: ad-hoc, not notarized');
  // Formulae only: the bundled libraries come from them, and a cask from an untrusted tap makes plain `brew list` fail.
  info.push(output('brew', ['list', '--formula', '--versions']));
}
if (rpmHost) {
  info.push(output('cat', ['/etc/os-release']));
  info.push(output('rpm', ['-qa', '--qf', '%{NAME} %{VERSION}-%{RELEASE}\n']).split('\n').sort().join('\n'));
} else if (process.platform === 'linux') {
  // linuxdeploy copied these libraries from Ubuntu's packages; docs/BUILDING.md fetches their source by this list.
  const appdir = path.join(bundle, 'appimage', 'Nuzky.AppDir');
  // linuxdeploy also copies whisper.cpp's libraries, which Nuzky itself builds, from usr/lib/Nuzky into usr/lib.
  const own = new Set(readdirSync(path.join(appdir, 'usr', 'lib', 'Nuzky')));
  const libs = output('find', [appdir, '-type', 'f', '-name', '*.so*', '-not', '-path', '*/usr/lib/Nuzky/*', '-printf', '%f\n'])
    .split('\n').filter((name) => !own.has(name));
  const owners = output('dpkg', ['-S', ...new Set(libs.map((name) => `*/${name}`))]).split('\n')
    .flatMap((line) => line.slice(0, line.lastIndexOf(': ')).split(', '));
  const sources = output('dpkg-query', ['-W', '-f=${source:Package} ${source:Version}\n', ...new Set(owners)]);
  info.push(`Ubuntu source packages of the libraries in the AppImage:\n${[...new Set(sources.split('\n'))].sort().join('\n')}`);
  info.push(output('dpkg-query', ['-W']));
}
writeFileSync(path.join(bundle, `build-info-${process.platform}.txt`), info.join('\n') + '\n');
