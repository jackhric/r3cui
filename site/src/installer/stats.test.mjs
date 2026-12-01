import assert from 'node:assert/strict';
import { afterEach, test } from 'node:test';
import { beforeSend, EVENTS, eventData, failed, installed } from './stats.mjs';

const host = '192.168.1.50';
const pin = '4821';
// The installer's state as the page holds it during an install.
const state = { host, pin, version: '0.4.0', kind: 'update', step: 'install', reason: 'wrong-pin', file: { name: `r3cui-${host}-${pin}.tar.gz` } };

const leaks = sent => [host, pin, 'r3cui-' + host].filter(secret => JSON.stringify(sent).includes(secret));

let sent = [];
globalThis.umami = { track: (name, data) => { sent.push({ name, data }); } };
afterEach(() => { sent = []; });

test('an event carries only the allowed fields', () => {
  assert.deepEqual(eventData(state), { version: '0.4.0', kind: 'update', step: 'install', reason: 'wrong-pin' });
});

test('the address and the PIN in the installer state never reach Umami', () => {
  installed({ ...state, confirmed: true });
  failed(state);
  assert.equal(sent.length, 2);
  assert.deepEqual(leaks(sent), []);
});

test('a value outside its closed list is replaced, not passed on', () => {
  failed({ version: `r3cui-${host}.tar.gz`, kind: host, step: pin, reason: `No answer from ${host}` });
  assert.deepEqual(sent, [{ name: EVENTS.failed, data: { version: 'custom', reason: 'unknown' } }]);
});

test('beforeSend cuts the address to its path and drops anything that is not ours', () => {
  const page = { website: 'w', url: `https://jackhric.github.io/r3cui/install/?host=${host}#${pin}`, referrer: `/r3cui/docs/?pin=${pin}`, title: 'r3cui Web Installer' };
  const pageview = beforeSend('event', page);
  assert.equal(pageview.url, 'https://jackhric.github.io/r3cui/install/');
  assert.equal(pageview.referrer, '/r3cui/docs/');
  const event = beforeSend('event', { ...page, name: EVENTS.failed, data: state });
  assert.deepEqual(leaks(event), []);
  assert.equal(beforeSend('event', { ...page, name: 'something-else', data: { host } }), null);
  assert.equal(beforeSend('identify', { ...page, data: { pin } }), null);
});

test('a missing or broken tracker does not throw', () => {
  globalThis.umami = undefined;
  assert.doesNotThrow(() => installed(state));
  globalThis.umami = { track: () => { throw new Error('blocked'); } };
  assert.doesNotThrow(() => failed(state));
  globalThis.umami = { track: () => Promise.reject(new Error('blocked')) };
  assert.doesNotThrow(() => failed(state));
});
