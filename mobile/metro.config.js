const path = require('path');

const { getDefaultConfig } = require('expo/metro-config');

const config = getDefaultConfig(__dirname);

// The editor uses the desktop's helpers in src/lib that need neither Tauri nor a page, and the presets those read.
// What they need from npm comes from this folder's packages, as an EAS build has no others.
config.watchFolders = [...config.watchFolders, path.join(__dirname, '../src/lib'), path.join(__dirname, '../assets/presets')];
config.resolver.nodeModulesPaths = [...config.resolver.nodeModulesPaths, path.join(__dirname, 'node_modules')];

module.exports = config;
