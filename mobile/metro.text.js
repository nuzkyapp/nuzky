const fs = require('node:fs');
const path = require('node:path');
const { getCacheKey: hashFiles } = require('@expo/metro/metro-cache-key');
const upstream = require('@expo/metro-config/babel-transformer');

const ICONS = 'lucide-react-native';
const iconList = path.join(__dirname, 'node_modules', ICONS, 'dist/esm/lucide-react-native.mjs');

let files;
function iconFile(name) {
  files ??= new Map(
    [...fs.readFileSync(iconList, 'utf8').matchAll(/export \{([^}]*)\} from '\.\/icons\/([^']+)\.mjs'/g)].flatMap(([, names, file]) =>
      [...names.matchAll(/default as (\w+)/g)].map(([, icon]) => [icon, file]),
    ),
  );
  return files.get(name);
}

function refuse(at) {
  throw at.buildCodeFrameError(`Import icons as import { Name } from '${ICONS}': any other form bundles all of them.`);
}

function refuseReexport(at) {
  if (at.node.source?.value === ICONS && at.node.exportKind !== 'type') refuse(at);
}

const importIconsByFile = ({ types: t }) => ({
  visitor: {
    ImportDeclaration(at) {
      const { source, specifiers, importKind } = at.node;
      if (source.value !== ICONS || importKind === 'type') return;
      if (specifiers.length === 0 || !specifiers.every((s) => t.isImportSpecifier(s))) refuse(at);
      const imports = specifiers
        .filter((s) => s.importKind !== 'type')
        .map(({ imported, local }) => {
          const name = imported.name ?? imported.value;
          const file = iconFile(name);
          if (!file) throw at.buildCodeFrameError(`${ICONS} has no icon named ${name}.`);
          return t.importDeclaration([t.importDefaultSpecifier(local)], t.stringLiteral(`${ICONS}/icons/${file}`));
        });
      if (imports.length > 0) at.replaceWithMultiple(imports);
      else at.remove();
    },
    ExportNamedDeclaration: refuseReexport,
    ExportAllDeclaration: refuseReexport,
    CallExpression(at) {
      const { callee, arguments: args } = at.node;
      const loads = t.isImport(callee) || t.isIdentifier(callee, { name: 'require' });
      if (loads && t.isStringLiteral(args[0], { value: ICONS })) refuse(at);
    },
  },
});

module.exports.transform = ({ src, plugins = [], ...file }) =>
  upstream.transform({
    ...file,
    src: file.filename.endsWith('.md') ? `module.exports = ${JSON.stringify(src)};` : src,
    plugins: src.includes(ICONS) ? [...plugins, importIconsByFile] : plugins,
  });

module.exports.getCacheKey = (options) => `${upstream.getCacheKey(options)}$${hashFiles([__filename, iconList])}`;
