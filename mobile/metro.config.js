const path = require('node:path');
const { getDefaultConfig } = require('expo/metro-config');

const config = getDefaultConfig(__dirname);

// The desktop's helpers in src/lib that need neither Tauri nor a page, and the presets those read, are bundled into the
// phone app too, as the notes of each version in src/whats-new are. What they need from npm comes from this folder's packages, as an EAS build has no others.
const shared = ['../src/lib', '../src/whats-new', '../assets/presets'].map((folder) => path.join(__dirname, folder));
config.watchFolders = [...config.watchFolders, ...shared];
config.resolver.nodeModulesPaths = [path.join(__dirname, 'node_modules')];
config.resolver.sourceExts.push('md');
config.transformer.babelTransformerPath = require.resolve('./metro.text.js');

module.exports = config;
