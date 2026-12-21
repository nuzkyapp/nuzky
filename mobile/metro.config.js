const path = require('node:path');
const { getDefaultConfig } = require('expo/metro-config');

const config = getDefaultConfig(__dirname);

/** The desktop's helpers without Tauri or the DOM, such as `transcript.ts`, are bundled into the phone app too. */
config.watchFolders = [...config.watchFolders, path.join(__dirname, '..', 'src', 'lib')];
config.resolver.nodeModulesPaths = [path.join(__dirname, 'node_modules')];

module.exports = config;
