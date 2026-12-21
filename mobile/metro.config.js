const path = require('node:path');
const { getDefaultConfig } = require('expo/metro-config');

const config = getDefaultConfig(__dirname);
// The desktop's helpers that need neither Tauri nor a browser, which the phone shares.
config.watchFolders = [...config.watchFolders, path.resolve(__dirname, '../src/lib')];

module.exports = config;
