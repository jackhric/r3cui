// What the web installer tells Umami: one event when an install ends, and nothing about the remote. The page knows
// the remote's address and its PIN; neither is a field here, and every value sent is checked against a closed list
// or a version pattern, so nothing the person typed can reach the statistics.

export const EVENTS = { installed: 'r3cui-install-succeeded', failed: 'r3cui-install-failed' };

export const REASONS = [
  'unreachable', // no answer from the remote
  'wrong-pin', // the remote refused the PIN
  'remote-error', // the remote answered the status call with an error
  'download-failed', // this site could not hand over the release archive
  'upload-failed', // the connection dropped while sending the archive
  'rejected', // the remote refused the archive
  'unknown',
];
export const KINDS = ['install', 'update', 'reinstall'];
export const STEPS = ['connect', 'install'];

// A release's version from release.json. Anything else, such as an archive the person chose, is `custom`.
const VERSION = /^\d+\.\d+\.\d+(?:-[0-9A-Za-z.]+)?$/;

export function eventData({ version, kind, step, reason, confirmed } = {}) {
  const data = { version: typeof version === 'string' && VERSION.test(version) ? version : 'custom' };
  if (KINDS.includes(kind)) data.kind = kind;
  if (STEPS.includes(step)) data.step = step;
  if (reason !== undefined) data.reason = REASONS.includes(reason) ? reason : 'unknown';
  if (typeof confirmed === 'boolean') data.confirmed = confirmed;
  return data;
}

const RELATIVE = 'http://relative.invalid';
function bare(url) {
  if (!url) return url;
  try {
    const u = new URL(url, RELATIVE);
    return u.origin === RELATIVE ? u.pathname : u.origin + u.pathname;
  } catch {
    return '';
  }
}

// Umami's `data-before-send` hook, so even a call that skips `track` sends only a pageview or one of the two events,
// with the page's address cut to its path.
export function beforeSend(type, payload) {
  if (type !== 'event' || !payload) return null;
  const clean = { ...payload, url: bare(payload.url), referrer: bare(payload.referrer) };
  if (payload.name === undefined) return clean;
  if (!Object.values(EVENTS).includes(payload.name)) return null;
  return { ...clean, data: eventData(payload.data) };
}

// A blocked, missing or failing tracker costs the install nothing.
function track(name, fields) {
  try {
    Promise.resolve(globalThis.umami?.track(name, eventData(fields))).catch(() => {});
  } catch {}
}

export const installed = fields => track(EVENTS.installed, fields);
export const failed = fields => track(EVENTS.failed, fields);
