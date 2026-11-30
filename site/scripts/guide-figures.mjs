// Draws the guide's pictures: the Remote 3 photo with r3cui's screens in it, and rows of screens.
// Each figure is a small HTML page, shot with headless Chrome and trimmed to its panel.
// Usage: node scripts/guide-figures.mjs [name...]   (CHROME=path/to/chrome to override the browser; needs ImageMagick)
// Stills come from docs/images/guide/screens (480×800 screens from `remote-ui --demo --steps`); see scripts/dev.md.
import { spawnSync } from 'node:child_process';
import { mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';

const root = resolve(dirname(fileURLToPath(import.meta.url)), '../..');
const out = join(root, 'docs/images/guide');
const url = path => pathToFileURL(join(root, path)).href;
const still = name => url(`docs/images/guide/screens/${name}.png`);
const fonts = 'crates/r3cui/ui/assets/fonts';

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
const KEYS_END = 1812;

const css = `
@font-face { font-family: Inter; font-weight: 400; src: url(${url(`${fonts}/Inter-400.ttf`)}); }
@font-face { font-family: Inter; font-weight: 500; src: url(${url(`${fonts}/Inter-500.ttf`)}); }
* { box-sizing: border-box; margin: 0; }
html, body { background: transparent; }
body { font: 400 15px/1.35 Inter, sans-serif; color: #f2f2f3; padding: 20px; }
.panel { display: inline-flex; gap: 30px; padding: 38px 40px; background: #0c0c0e; border-radius: 26px; align-items: flex-start; }
.item { display: flex; flex-direction: column; gap: 16px; }
.cap b { display: block; font-weight: 500; font-size: 19px; }
.cap span { display: block; color: #a0a0a8; font-size: 15px; margin-top: 3px; }
.cap i { font-style: normal; color: #E8343A; }
.remote { position: relative; overflow: hidden; }
.remote > div { position: absolute; left: 0; }
.remote img { position: absolute; display: block; }
.glyphs { position: absolute; background: #E8343A; -webkit-mask-size: 100% 100%; -webkit-mask-repeat: no-repeat; }
.ring { position: absolute; border: 2.5px solid #E8343A; box-shadow: 0 0 14px #E8343Acc, inset 0 0 10px #E8343A55; }
.badge { position: absolute; width: 26px; height: 26px; margin: -13px 0 0 -13px; border-radius: 50%; font: 500 14px/26px Inter; text-align: center; }
.badge.red, .n.red { background: #E8343A; color: #fff; }
.badge.white, .n.white { background: #f2f2f3; color: #0c0c0e; }
.screen { display: block; border-radius: 14px; border: 1px solid #2a2a2f; }
.list { width: 430px; display: flex; flex-direction: column; gap: 11px; }
.list h3 { font: 500 13px Inter; letter-spacing: .08em; text-transform: uppercase; color: #a0a0a8; margin: 6px 0 2px; }
.list h3:not(:first-child) { margin-top: 18px; }
.line { display: flex; gap: 14px; align-items: baseline; }
.n { flex: none; width: 26px; height: 26px; border-radius: 50%; font: 500 14px/26px Inter; text-align: center; }
.line b { font-weight: 500; font-size: 17px; }
.line span { color: #a0a0a8; }
`;

function remote({ screen, rings = [], badges = [], from = 0, to = KEYS_END, scale = 0.36 }) {
  const px = v => `${(v * scale).toFixed(1)}px`;
    const s = PHOTO.screen;
  return `<div class="remote" style="width:${px(PHOTO.w)};height:${px(to - from)}"><div style="top:${px(-from)};width:${px(PHOTO.w)};height:${px(PHOTO.h)}">
    <div style="left:${px(s.x)};top:${px(s.y)};width:${px(s.w)};height:${px(s.h)};background:#000"></div>
    ${screen ? `<img src="${still(screen)}" style="left:${px(s.x)};top:${px(s.y)};width:${px(s.w)};height:${px(s.h)}">` : ''}
    <img src="${url('docs/design/device/remote3-full-screen-cut.png')}" style="left:0;top:0;width:${px(PHOTO.w)}">
    <div class="glyphs" style="top:0;width:${px(PHOTO.w)};height:${px(PHOTO.h)};-webkit-mask-image:url(${url('crates/r3cui/ui/assets/remote/glyphs.png')})"></div>
    ${rings.map(name => `<div class="ring" style="${box(KEYS[name])}"></div>`).join('')}
    ${badges.map(([name, n, colour, dx = 0]) => { const k = KEYS[name]; return `<div class="badge ${colour}" style="left:${px(k.x + k.w / 2 + dx)};top:${px(k.y + k.h / 2)}">${n}</div>`; }).join('')}
  </div></div>`;
}

const cap = (title, sub) => `<div class="cap"><b>${title}</b>${sub ? `<span>${sub}</span>` : ''}</div>`;
const screenItem = ({ screen, title, sub, width = 216, image }) =>
  `<div class="item" style="width:${width}px"><img class="screen" src="${image ?? still(screen)}" style="width:${width}px">${cap(title, sub)}</div>`;
const remoteItem = ({ title, sub, ...r }) => `<div class="item" style="width:${(PHOTO.w * (r.scale ?? 0.36)).toFixed(1)}px">${remote(r)}${cap(title, sub)}</div>`;
const panel = (items, cls = '') => `<div class="panel ${cls}">${items.join('')}</div>`;

const keyLines = (heading, lines) => `<h3>${heading}</h3>` + lines.map(([n, colour, title, sub]) =>
  `<div class="line"><div class="n ${colour}">${n}</div><div><b>${title}</b><br><span>${sub}</span></div></div>`).join('');

const figures = {
  keys: () => panel([
    remote({ from: 836, scale: 0.56, badges: [
      ['strip', 1, 'red', -190], ['home', 2, 'red', -78], ['power', 3, 'red', -34], ['plus', 4, 'red'], ['minus', 4, 'red'], ['mute', 5, 'red', -34], ['voice', 6, 'red', 34], ['menu', 7, 'red', 36],
      ['back', 8, 'white', 34], ['dpad', 9, 'white'], ['channel-up', 10, 'white'], ['channel-down', 10, 'white'], ['record', 11, 'white', -36], ['transport', 11, 'white', -64],
    ] }),
    `<div class="list">${keyLines('Always the same', [
      [1, 'red', 'Touch strip', 'Slide for volume. Double-tap to mute.'],
      [2, 'red', 'Home', 'Tap: the home screen. Hold: your inputs.'],
      [3, 'red', 'Power', 'Hold: turn your theater on or off.'],
      [4, 'red', 'Volume + and −', 'One step for each press.'],
      [5, 'red', 'Mute', 'Mute and unmute.'],
      [6, 'red', 'Voice', 'Hold and talk. Let go when you are done.'],
      [7, 'red', 'Menu', 'Hold: r3cui’s menu. A tap goes to the input.'],
    ])}${keyLines('Follow the input you are on', [
      [8, 'white', 'Back', 'Back on the device. Also closes r3cui’s pages.'],
      [9, 'white', 'D-pad and OK', 'Move and select on the device.'],
      [10, 'white', 'Channel up and down', 'Sent to the device.'],
      [11, 'white', 'Record, previous, stop, play, next', 'Sent to the device.'],
    ])}</div>`,
  ]),

  'global-control': () => panel([
    remoteItem({ screen: 'volume', rings: ['strip', 'plus', 'minus', 'mute'], title: 'Volume', sub: 'The + and − keys, the touch strip, and mute.' }),
    remoteItem({ screen: 'inputs', rings: ['home'], title: 'Inputs', sub: 'Hold Home, then pick one.' }),
    remoteItem({ screen: 'power-hold', rings: ['power'], title: 'Power', sub: 'Hold Power until the ring is full.' }),
    remoteItem({ screen: 'voice-listening', rings: ['voice'], title: 'Voice', sub: 'Hold the voice key and talk.' }),
  ]),

  menu: () => panel([
    remoteItem({ screen: 'home', rings: ['home'], title: 'Tap Home', sub: 'The home screen of the input you are on.' }),
    remoteItem({ screen: 'menu', rings: ['menu'], title: 'Hold Menu', sub: 'r3cui’s menu: Wi-Fi, Integrations, Hardware, System.' }),
  ]),

  kodi: () => panel([
    remoteItem({ screen: 'playing', rings: ['transport'], title: 'Now playing', sub: 'The poster, the time left and when it ends.' }),
    remoteItem({ screen: 'library', rings: ['dpad'], title: 'Library wall', sub: 'Follows Kodi’s list as you move through it.' }),
    remoteItem({ screen: 'audio', title: 'Audio and subtitles', sub: 'Pick a track by its real name.' }),
  ]),

  voice: () => panel([
    remoteItem({ screen: 'voice-listening', rings: ['voice'], title: 'Hold and talk', sub: 'The light follows your voice.' }),
    remoteItem({ screen: 'voice-answer', title: 'Let go', sub: 'What was heard, then the answer.' }),
  ]),

  'add-integration': () => panel([
    screenItem({ screen: 'menu', title: '<i>1</i>&ensp;Hold Menu', sub: 'Pick Integrations.' }),
    screenItem({ screen: 'integrations', title: '<i>2</i>&ensp;Manage integrations', sub: 'The last row.' }),
    screenItem({ screen: 'add-integration', title: '<i>3</i>&ensp;Add integration', sub: 'Pick the one you want.' }),
    screenItem({ screen: 'kodi-setup', title: '<i>4</i>&ensp;Fill it in', sub: 'Most need only an address.' }),
  ]),

  'global-control-setup': () => panel([
    screenItem({ screen: 'integrations', title: '<i>1</i>&ensp;Global control', sub: 'In Menu, Integrations.' }),
    screenItem({ screen: 'global-control', title: '<i>2</i>&ensp;Pick a job', sub: 'Volume, Inputs, Power or Voice.' }),
    screenItem({ screen: 'global-volume', title: '<i>3</i>&ensp;Pick the device', sub: 'Usually your receiver or TV.' }),
  ]),

  'input-settings': () => panel([
    screenItem({ screen: 'inputs-settings', title: '<i>1</i>&ensp;Inputs', sub: 'In Menu, Integrations.' }),
    screenItem({ screen: 'input', title: '<i>2</i>&ensp;One input', sub: 'Name, icon, colour, order and its two slots.' }),
    screenItem({ screen: 'icon', title: '<i>3</i>&ensp;Icon', sub: 'Consoles, PCs, players and more.' }),
  ]),

  'hand-made-input': () => panel([
    screenItem({ screen: 'inputs-settings', title: '<i>1</i>&ensp;Add input', sub: 'The last row of Inputs.' }),
    screenItem({ screen: 'add-input', title: '<i>2</i>&ensp;Name it', sub: 'Then pick what its keys and screen use.' }),
  ]),

  configurator: () => panel([
    screenItem({ screen: 'system', title: '<i>1</i>&ensp;System', sub: 'Tap Configure.' }),
    screenItem({ screen: 'configurator-on', title: '<i>2</i>&ensp;Turn on', sub: 'Scan the code or type the address.' }),
    screenItem({ image: still('web'), width: 442, title: '<i>3</i>&ensp;Set up in your browser', sub: 'The same settings, with a real keyboard.' }),
  ]),

  tour: () => panel([
    screenItem({ screen: 'tour-welcome', width: 180, title: 'Welcome' }),
    screenItem({ screen: 'tour-integrations', width: 180, title: 'Integrations' }),
    screenItem({ screen: 'tour-global', width: 180, title: 'Global control' }),
    screenItem({ screen: 'tour-keys', width: 180, title: 'Your keys' }),
    screenItem({ screen: 'tour-setup', width: 180, title: 'Set up' }),
  ]),

  system: () => panel([
    screenItem({ screen: 'system', title: 'System', sub: 'Updates, Configure, the bridge.' }),
    screenItem({ screen: 'sound', title: 'Sound &amp; Haptics', sub: 'In Menu, Hardware.' }),
    screenItem({ screen: 'reset', title: 'Reset', sub: 'Hold OK to start over.' }),
  ]),

};

const chrome = process.env.CHROME ?? ['google-chrome', 'chromium', 'chromium-browser'].find(c => spawnSync('which', [c]).status === 0);
if (!chrome) throw new Error('no Chrome found; set CHROME');
const tmp = mkdtempSync(join(tmpdir(), 'guide-figures-'));
const names = process.argv.length > 2 ? process.argv.slice(2) : Object.keys(figures);
for (const name of names) {
  if (!figures[name]) throw new Error(`no figure named ${name}`);
  const html = join(tmp, `${name}.html`), png = join(tmp, `${name}.png`);
  writeFileSync(html, `<!doctype html><meta charset="utf-8"><style>${css}</style>${figures[name]()}`);
  const shot = spawnSync(chrome, ['--headless=new', '--disable-gpu', '--hide-scrollbars', '--allow-file-access-from-files', '--force-device-scale-factor=2',
    '--default-background-color=00000000', '--window-size=1400,1500', '--virtual-time-budget=3000', `--screenshot=${png}`, pathToFileURL(html).href], { stdio: 'ignore' });
  if (shot.status !== 0) throw new Error(`chrome exited ${shot.status} for ${name}`);
  const trim = spawnSync('magick', [png, '-trim', '+repage', '-quality', '88', join(out, `${name}.webp`)], { stdio: 'inherit' });
  if (trim.status !== 0) throw new Error(`magick failed for ${name}`);
  console.log(`wrote docs/images/guide/${name}.webp`);
}
rmSync(tmp, { recursive: true, force: true });
