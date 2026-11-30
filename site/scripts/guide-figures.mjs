// Draws the guide's pictures: the Remote 3 photo with r3cui's screens in it, rows of screens, and the diagrams.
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
.diagram { flex-direction: column; gap: 22px; align-items: stretch; }
.diagram h2 { font: 500 13px Inter; letter-spacing: .08em; text-transform: uppercase; color: #a0a0a8; }
.flow { display: flex; align-items: center; gap: 12px; }
.box { border: 1px solid #2a2a2f; background: #151518; border-radius: 14px; padding: 14px 18px; min-width: 150px; }
.box b { display: block; font-weight: 500; font-size: 17px; }
.box span { display: block; color: #a0a0a8; font-size: 14px; margin-top: 2px; }
.box.wide { width: 200px; }
.box.mid { width: 170px; }
.box.dev { width: 290px; }
.box.red { border-color: #E8343A; background: #E8343A1f; }
.box.dim { border-style: dashed; background: transparent; }
.arrow { color: #a0a0a8; font-size: 13px; text-align: center; min-width: 64px; }
.arrow::after { content: ''; display: block; height: 0; border-top: 2px solid #55555c; margin-top: 4px; position: relative; }
.arrow::before { content: ''; float: right; margin-top: 18px; border: 5px solid transparent; border-left-color: #55555c; margin-right: -8px; }
.stack { display: flex; flex-direction: column; gap: 10px; }
.cols { display: flex; gap: 26px; }
.col { flex: 1; display: flex; flex-direction: column; gap: 10px; }
.note { color: #a0a0a8; font-size: 14px; max-width: 760px; }
.verdict { font-weight: 500; font-size: 16px; }
.verdict.good { color: #3ddc84; }
.verdict.bad { color: #E8343A; }
`;

function remote({ screen, rings = [], badges = [], from = 0, to = KEYS_END, scale = 0.36 }) {
  const px = v => `${(v * scale).toFixed(1)}px`;
  const box = k => `left:${px(k.x)};top:${px(k.y)};width:${px(k.w)};height:${px(k.h)};border-radius:${px(k.r)}`;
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
const box = (title, sub, cls = '') => `<div class="box ${cls}"><b>${title}</b>${sub ? `<span>${sub}</span>` : ''}</div>`;
const arrow = (label = '') => `<div class="arrow">${label || '&nbsp;'}</div>`;
const flow = (...parts) => `<div class="flow">${parts.join('')}</div>`;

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

  'how-it-works': () => panel([
    '<h2>r3cui talks to your devices itself, over Wi-Fi</h2>',
    `<div class="flow">${box('Remote 3', 'running r3cui', 'red')}${arrow('Wi-Fi')}<div class="stack">
      ${flow(box('Home Assistant', 'integration', 'wide'), arrow(), box('Receiver, TV', 'volume, inputs, power', 'dev'))}
      ${flow(box('Kodi', 'integration', 'wide'), arrow(), box('Kodi', 'playback and library', 'dev'))}
      ${flow(box('Android TV', 'integration', 'wide'), arrow(), box('Android TV box', 'keys, the app in front, power', 'dev'))}
    </div></div>`,
    '<div class="note">An integration is r3cui’s own connection to one program or device. Unfolded Circle’s software still runs the remote itself: battery, Wi-Fi, the screen and the microphone.</div>',
  ], 'diagram'),

  model: () => panel([
    '<h2>Global control: the same on every input</h2>',
    flow(`<div class="stack">${flow(box('Volume', '', 'red'), box('Inputs', '', 'red'), box('Power', '', 'red'), box('Voice', '', 'red'))}</div>`, arrow(), box('Home Assistant', 'your receiver or TV')),
    '<h2 style="margin-top:14px">Each input: its own keys and screen</h2>',
    `<div class="stack">
      ${flow(box('KODI', 'input', 'wide'), arrow('keys'), box('Kodi', '', 'mid'), arrow('screen'), box('Now playing, library', '', 'wide'))}
      ${flow(box('ANDROID TV', 'input', 'wide'), arrow('keys'), box('Android TV', '', 'mid'), arrow('screen'), box('The app in front', '', 'wide'))}
      ${flow(box('PLAYSTATION 5', 'input', 'wide'), arrow('keys'), box('Nothing', '', 'dim mid'), arrow('screen'), box('Its icon', '', 'dim wide'))}
    </div>`,
    '<div class="note">Volume, inputs, power and voice always go to the same place. Every other key, and the screen, follow the input you are on.</div>',
  ], 'diagram'),

  'voice-path': () => panel([
    '<h2>Where your voice goes</h2>',
    flow(box('Voice key', 'hold and talk', 'red'), arrow(), box('The remote’s core', 'owns the microphone'), arrow(), box('r3cui bridge', 'passes the audio on'), arrow(), box('r3cui', ''), arrow('Wi-Fi'), box('Home Assistant', 'Assist')),
    '<div class="note">The remote gives microphone audio to integrations only, never to the screen software. The bridge is a small integration that r3cui installs to receive that audio and hand it over. It has no settings.</div>',
  ], 'diagram'),

  'hand-made': () => panel([
    `<div class="cols">
      <div class="col"><h2>An input from your receiver</h2>${box('You pick PLAYSTATION 5', 'in the input list')}${box('The receiver switches', 'r3cui tells it to')}<div class="verdict good">The remote and the room agree</div></div>
      <div class="col"><h2>A hand-made input</h2>${box('You pick PLAYSTATION 5', 'in the input list')}${box('Nothing is sent', 'r3cui only changes its own keys and screen', 'dim')}<div class="verdict bad">You switch the receiver or TV yourself</div></div>
    </div>`,
  ], 'diagram'),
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
