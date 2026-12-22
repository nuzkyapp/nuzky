const upstream = require('@expo/metro-config/babel-transformer');

/** A Markdown file imported by the app is its text. */
module.exports.transform = (file) =>
  upstream.transform(file.filename.endsWith('.md') ? { ...file, src: `module.exports = ${JSON.stringify(file.src)};` } : file);
