// Draws the guide's pictures on a clear background, so they sit on a light or a dark page: the Remote 3 photo with one of
// r3cui's screens in it (`r-*` with keys ringed, `v-*` without, and `keys`), and the screens alone with rounded corners (`s-*`). The words beside them are
// the page's own. Each picture is a small HTML page, shot with headless Chrome and trimmed.
// Usage: node scripts/guide-figures.mjs [name...]   (CHROME=path/to/chrome to override the browser; needs ImageMagick)
// Stills come from docs/images/guide/screens (screens from `remote-ui --demo --steps`); see scripts/dev.md.
import { spawnSync } from 'node:child_process';
import { mkdtempSync, readdirSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';

const root = resolve(dirname(fileURLToPath(import.meta.url)), '../..');
const out = join(root, 'docs/images/guide');
const url = path => pathToFileURL(join(root, path)).href;
const still = name => url(`docs/images/guide/screens/${name}.png`);

// The photo's own pixels (`Device` in crates/r3cui/ui/theme.slint).
const PHOTO = { w: 544, h: 2352, screen: { x: 32, y: 25, w: 480, h: 800 } };
const KEYS = {
  strip: { x: 36, y: 852, w: 472, h: 62, r: 31 },
  back: { x: 15, y: 950, w: 125, h: 90, r: 22 },
  home: { x: 148, y: 950, w: 248, h: 90, r: 22 },
  power: { x: 404, y: 950, w: 125, h: 90, r: 22 },
  plus: { x: 39, y: 1086, w: 72, h: 72, r: 36 },
  minus: { x: 39, y: 1476, w: 72, h: 72, r: 36 },
  'channel-up': { x: 430, y: 1086, w: 72, h: 72, r: 36 },
  'channel-down': { x: 430, y: 1476, w: 72, h: 72, r: 36 },
  dpad: { x: 74, y: 1124, w: 396, h: 396, r: 198 },
  mute: { x: 15, y: 1597, w: 122, h: 90, r: 22 },
  record: { x: 145, y: 1597, w: 122, h: 90, r: 22 },
  menu: { x: 276, y: 1597, w: 122, h: 90, r: 22 },
  voice: { x: 407, y: 1597, w: 122, h: 90, r: 22 },
  transport: { x: 15, y: 1695, w: 514, h: 92, r: 22 },
};
// Where a picture of the keys stops: under the last row, fading out.
const KEYS_END = 1880;
const FADE = 80;

const css = `
@font-face { font-family: Inter; font-weight: 500; src: url(${url('crates/r3cui/ui/assets/fonts/Inter-500.ttf')}); }
* { box-sizing: border-box; margin: 0; }
html, body { background: transparent; }
body { padding: 30px; }
.remote { position: relative; overflow: hidden; }
.remote > div { position: absolute; left: 0; }
.remote img { position: absolute; display: block; }
.glyphs { position: absolute; background: #E8343A; -webkit-mask-size: 100% 100%; -webkit-mask-repeat: no-repeat; }
.ring { position: absolute; border: 2.5px solid #E8343A; box-shadow: 0 0 14px #E8343Acc, inset 0 0 10px #E8343A55; }
.badge { position: absolute; width: 26px; height: 26px; margin: -13px 0 0 -13px; border-radius: 50%; font: 500 14px/26px Inter; text-align: center; }
.badge.red { background: #E8343A; color: #fff; }
.badge.white { background: #f2f2f3; color: #0c0c0e; }
.screen { display: block; border-radius: 18px; }
`;

function remote({ screen, rings = [], badges = [], from = 0, to = KEYS_END, scale = 0.5 }) {
  const px = v => `${(v * scale).toFixed(1)}px`;
  const box = k => `left:${px(k.x)};top:${px(k.y)};width:${px(k.w)};height:${px(k.h)};border-radius:${px(k.r)}`;
  const s = PHOTO.screen;
  const height = (to - from) * scale;
  const top = from > 0 ? `transparent, #000 ${FADE * scale}px` : '#000';
  const fade = `-webkit-mask-image:linear-gradient(${top}, #000 ${(height - FADE * scale).toFixed(1)}px, transparent)`;
  return `<div class="remote" style="width:${px(PHOTO.w)};height:${height.toFixed(1)}px;${fade}"><div style="top:${px(-from)};width:${px(PHOTO.w)};height:${px(PHOTO.h)}">
    <div style="position:absolute;left:${px(s.x)};top:${px(s.y)};width:${px(s.w)};height:${px(s.h)};background:#000"></div>
    ${screen ? `<img src="${still(screen)}" style="left:${px(s.x)};top:${px(s.y)};width:${px(s.w)};height:${px(s.h)}">` : ''}
    <img src="${url('docs/design/device/remote3-full-screen-cut.png')}" style="left:0;top:0;width:${px(PHOTO.w)}">
    <div class="glyphs" style="top:0;width:${px(PHOTO.w)};height:${px(PHOTO.h)};-webkit-mask-image:url(${url('crates/r3cui/ui/assets/remote/glyphs.png')})"></div>
    ${rings.map(name => `<div class="ring" style="${box(KEYS[name])}"></div>`).join('')}
    ${badges.map(([name, n, colour, dx = 0]) => { const k = KEYS[name]; return `<div class="badge ${colour}" style="left:${px(k.x + k.w / 2 + dx)};top:${px(k.y + k.h / 2)}">${n}</div>`; }).join('')}
  </div></div>`;
}

const remotes = {
  keys: { from: 800, scale: 0.56, badges: [
    ['strip', 1, 'red', -190], ['home', 2, 'red', -78], ['power', 3, 'red', -34], ['plus', 4, 'red'], ['minus', 4, 'red'], ['mute', 5, 'red', -34],
    ['voice', 6, 'red', 34], ['menu', 7, 'red', 36], ['back', 8, 'white', 34], ['dpad', 9, 'white'], ['channel-up', 10, 'white'], ['channel-down', 10, 'white'],
    ['record', 11, 'white', -36], ['transport', 11, 'white', -64],
  ] },
  'r-volume': { screen: 'volume', rings: ['strip', 'plus', 'minus', 'mute'] },
  'r-inputs': { screen: 'inputs', rings: ['home'] },
  'r-power': { screen: 'power-hold', rings: ['power'] },
  'r-voice': { screen: 'voice-listening', rings: ['voice'] },
  'r-voice-answer': { screen: 'voice-answer' },
  'r-home': { screen: 'home', rings: ['home'] },
  'r-menu': { screen: 'menu', rings: ['menu'] },
  'r-playing': { screen: 'playing', rings: ['transport'] },
  'r-library': { screen: 'library', rings: ['dpad'] },
  'r-audio': { screen: 'audio' },
  // The remote alone, nothing pointed out (`v-*`).
  'v-playing': { screen: 'playing' },
  'v-library': { screen: 'library' },
  'v-home': { screen: 'home-kodi' },
  'v-voice': { screen: 'voice-listening' },
};

const figures = Object.fromEntries(Object.entries(remotes).map(([name, r]) => [name, () => remote(r)]));
for (const file of readdirSync(join(out, 'screens'))) {
  const name = file.replace(/\.png$/, '');
  figures[`s-${name}`] = () => `<img class="screen" src="${still(name)}" style="width:${name === 'web' ? 860 : 480}px">`;
}

const chrome = process.env.CHROME ?? ['google-chrome', 'chromium', 'chromium-browser'].find(c => spawnSync('which', [c]).status === 0);
if (!chrome) throw new Error('no Chrome found; set CHROME');
const tmp = mkdtempSync(join(tmpdir(), 'guide-figures-'));
const names = process.argv.length > 2 ? process.argv.slice(2) : Object.keys(figures);
for (const name of names) {
  if (!figures[name]) throw new Error(`no figure named ${name}`);
  const html = join(tmp, `${name}.html`), png = join(tmp, `${name}.png`);
  writeFileSync(html, `<!doctype html><meta charset="utf-8"><style>${css}</style>${figures[name]()}`);
  const scale = name.startsWith('s-') ? '1' : '2';
  const shot = spawnSync(chrome, ['--headless=new', '--disable-gpu', '--hide-scrollbars', '--allow-file-access-from-files', `--force-device-scale-factor=${scale}`,
    '--default-background-color=00000000', '--window-size=1000,1300', '--virtual-time-budget=3000', `--screenshot=${png}`, pathToFileURL(html).href], { stdio: 'ignore' });
  if (shot.status !== 0) throw new Error(`chrome exited ${shot.status} for ${name}`);
  const trim = spawnSync('magick', [png, '-trim', '+repage', '-quality', '88', join(out, `${name}.webp`)], { stdio: 'inherit' });
  if (trim.status !== 0) throw new Error(`magick failed for ${name}`);
  console.log(`wrote docs/images/guide/${name}.webp`);
}
rmSync(tmp, { recursive: true, force: true });
