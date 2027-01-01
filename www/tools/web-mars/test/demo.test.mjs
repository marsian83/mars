import assert from 'node:assert/strict';
import { mock, test } from 'node:test';

await import('../page/demo-files.js');
await import('../page/demo-live.js');
await import('../page/demo-core.js');

const APP = { id: 'editor', name: 'Editor', summary: 'Writes text', package: 'editor', source: 'repo' };

function demo(settingsIndex = []) {
  const topics = {
    audio: { sink: { name: 'Speakers', volume: 0.5, muted: false } }, 'audio.sinks': [], 'audio.sources': [], windows: { panel_glass: { presets: {} } }, display: {},
    wallpaper: {}, pointer: { in_effect: {} }, 'notify.apps': [], 'notify.list': [], 'notify.toasts': [], notify: {}, bar: {},
  };
  const data = {
    welcome: { topics: [] }, replies: {}, settingsIndex,
    topics: Object.fromEntries(Object.entries(topics).map(([name, value]) => [name, { data: value }])),
  };
  const store = { apps: { [APP.id]: APP }, categories: [], today: {}, recent: [], lists: {}, shots: {} };
  const files = { 'demo-store.json': store, 'demo-walls.json': { catalogs: {}, thumbs: {}, pointers: {} } };
  return globalThis.createDemoCore(data, { fetchJson: async (name) => files[name], has: () => true, ensureFile: async () => {} });
}

test('a chosen default app is kept', (t) => {
  t.after(() => mock.timers.reset());
  mock.timers.enable();
  const core = demo();
  core.command('handlers.set_role', { role: 'browser', app: 'org.mozilla.firefox' });
  const browser = core.topic('handlers.defaults').data.roles.find((role) => role.role === 'browser');
  assert.equal(browser.app.id, 'org.mozilla.firefox');
});

test('an install that is cancelled stops for good', async (t) => {
  t.after(() => mock.timers.reset());
  mock.timers.enable();
  const core = demo();
  await core.loadStore();
  core.command('store.run', { plan: `plan-${APP.id}` });
  mock.timers.tick(400);
  assert.equal(core.topic('store.job').data.stage, 'download');
  core.command('store.cancel', { job: 'job-1' });
  mock.timers.tick(20000);
  assert.equal(core.topic('store.job').data.stage, 'canceled');
  assert.equal(core.topic('store.installed').data.count, 0);
  core.command('store.run', { plan: `plan-${APP.id}` });
  mock.timers.tick(20000);
  assert.equal(core.topic('store.job').data.stage, 'done');
  assert.equal(core.topic('store.installed').data.count, 1);
});

test('a second install waits until the first has ended', async (t) => {
  t.after(() => mock.timers.reset());
  mock.timers.enable();
  const core = demo();
  await core.loadStore();
  core.command('store.run', { plan: `plan-${APP.id}` });
  assert.throws(() => core.command('store.run', { plan: `plan-${APP.id}` }), { code: 'busy' });
});

test('the first entry of a Settings page names it', (t) => {
  t.after(() => mock.timers.reset());
  mock.timers.enable();
  const index = [{ page: 'game', title: 'Games' }, { page: 'game', title: 'Games overlay' }, { page: 'apps', title: 'All Apps', words: ['games'] }];
  const core = demo(index);
  const { results } = core.command('settings.search', { query: 'games' });
  assert.deepEqual(results.map((row) => [row.title, row.page_name]), [['Games', 'Games'], ['Games overlay', 'Games'], ['All Apps', 'All Apps']]);
  core.command('launcher.activate', { row: 'page:game:Games' });
  assert.equal(core.topic('settings.page').data.row, '');
  core.command('launcher.activate', { row: 'page:game:Games overlay' });
  assert.equal(core.topic('settings.page').data.row, 'Games overlay');
});

test('Wi-Fi says it is not connected once a network is left, and Joining only while it joins', (t) => {
  t.after(() => mock.timers.reset());
  mock.timers.enable();
  const topics = {};
  const live = globalThis.createDemoLive({ publish: (name, value) => { topics[name] = value; } });
  live.start();
  const said = () => [topics.wifi.state, topics.wifi.sub, topics['wifi.bar'].kind, topics['wifi.bar'].tooltip];
  assert.deepEqual(said(), ['connected', 'Connected', 'connected', 'Mars Base']);
  live.handlers['wifi.disconnect']();
  assert.deepEqual(said(), ['disconnected', 'Not connected', 'disconnected', 'Not connected']);
  live.handlers['wifi.join']({ network: 'net1' });
  assert.deepEqual(said(), ['connecting', 'Joining…', 'connecting', 'Joining…']);
  mock.timers.tick(2000);
  assert.deepEqual(said(), ['connected', 'Connected', 'connected', 'Olympus Mons']);
  live.handlers['wifi.forget']({ known: 'net1' });
  assert.deepEqual(said(), ['disconnected', 'Not connected', 'disconnected', 'Not connected']);
});
