// Puts Akyba's icons into the iPhone app's asset catalog, drawn as the theme draws them: Cyberdeck's
// sharp versions, made by the Mac's own code (crates/akyba-core/src/files/sharp_icon.rs, through
// examples/sharp_icons.rs), with the theme's swaps from design/tokens.json applied. Icons only the
// phone needs come from ios/Icons. Run after changing either: node scripts/ios-icons.mjs
import { execFileSync } from 'node:child_process';
import { mkdirSync, readFileSync, readdirSync, rmSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';

const root = new URL('..', import.meta.url).pathname;
const catalog = join(root, 'ios/Akyba/Icons.xcassets');
const tokens = JSON.parse(readFileSync(join(root, 'design/tokens.json'), 'utf8'));
const theme =
  tokens.themes.themes.find((entry) => entry.id === (tokens.themes.default ?? 'cyberdeck')) ??
  tokens.themes.themes[0];
const swaps = theme.iconSwaps ?? {};
const sharp = JSON.parse(
  execFileSync(
    'cargo',
    [
      'run',
      '-q',
      '-p',
      'akyba-core',
      '--example',
      'sharp_icons',
      '--',
      join(root, 'crates/akyba/assets/icons'),
    ],
    { cwd: root, encoding: 'utf8' },
  ),
);

const icons = {};
for (const name of Object.keys(sharp)) icons[name] = sharp[swaps[name] ?? name] ?? sharp[name];
for (const file of readdirSync(join(root, 'ios/Icons')).filter((f) => f.endsWith('.svg'))) {
  icons[file.slice(0, -4)] = readFileSync(join(root, 'ios/Icons', file), 'utf8');
}

rmSync(catalog, { recursive: true, force: true });
mkdirSync(catalog, { recursive: true });
writeFileSync(
  join(catalog, 'Contents.json'),
  JSON.stringify({ info: { author: 'xcode', version: 1 } }, null, 2) + '\n',
);
// Each icon also as "<name>.large", its line thinned for drawing at a screen's 56pt picture, so it
// keeps the Mac's line weight there instead of growing with the icon.
for (const [name, svg] of Object.entries({ ...icons })) {
  icons[name + '.large'] = svg.replace(/stroke-width="2"/, 'stroke-width="0.75"');
}
for (const [name, svg] of Object.entries(icons)) {
  const set = join(catalog, name + '.imageset');
  mkdirSync(set);
  writeFileSync(join(set, name + '.svg'), svg);
  writeFileSync(
    join(set, 'Contents.json'),
    JSON.stringify(
      {
        images: [{ filename: name + '.svg', idiom: 'universal' }],
        info: { author: 'xcode', version: 1 },
        properties: {
          'preserves-vector-representation': true,
          'template-rendering-intent': 'template',
        },
      },
      null,
      2,
    ) + '\n',
  );
}
console.log(Object.keys(icons).length + ' icons in ' + catalog);
