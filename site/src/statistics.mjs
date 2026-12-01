// Umami statistics at stats.omnosoftware.com. Every site under jackhric.github.io shares
// this one website, so pages show up there by path (/r3cui/, /decky-toolkit/, /boilerRomM/, ...).
// Used by Starlight's `head` config (docs pages) and by components/Statistics.astro (the landing page).
// Production builds only; `data-domains` also keeps any other host out of the numbers.
export const origin = 'https://stats.omnosoftware.com';
const websiteId = '8cda325e-240c-4aa8-9b86-25c3cddbda05';
// How long the privacy notice (docs/privacy) promises statistics are kept. True only while the server deletes
// what is older: Umami keeps everything unless told otherwise.
export const RETENTION_MONTHS = 12;

// Who to write to about any of it.
export const CONTACT = 'hi@jackhric.com';

const tracker = { defer: true, src: `${origin}/getinfo.js`, 'data-website-id': websiteId, 'data-domains': 'jackhric.github.io' };

export const statisticsHead = [
  { tag: 'script', attrs: tracker },
  {
    tag: 'script',
    attrs: {
      defer: true,
      src: `${origin}/recorder.js`,
      'data-website-id': websiteId,
      'data-sample-rate': '1',
      'data-mask-level': 'moderate',
      'data-max-duration': '300000',
    },
  },
];

// The web installer, where a PIN and the remote's address are typed. The tracker reports the page without its query or
// hash, and installer/stats.mjs's `beforeSend` (named here) has the last word on what goes.
export const installerStatistics = { ...tracker, 'data-exclude-search': 'true', 'data-exclude-hash': 'true', 'data-before-send': 'r3cuiBeforeSend' };

// Its sessions. The server's settings for the website decide the rest, and every input is masked at any of them; the
// page marks where it shows the remote's address with `MASKED`, which is masked as inputs are.
export const installerSessions = { defer: true, src: `${origin}/recorder.js`, 'data-website-id': websiteId };
export const MASKED = 'rr-mask';
