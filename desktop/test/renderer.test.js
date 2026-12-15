'use strict';
/**
 * Headless UI test: loads the real renderer (app/renderer.js) in jsdom,
 * backed by the real API client (app/client.js) talking to the mock phone
 * server. Exercises pairing screen -> pair -> conv list -> open chat ->
 * send -> realtime incoming. This is NOT a Windows run of the .exe.
 *   node test/renderer.test.js
 */
const assert = require('assert');
const fs = require('fs');
const path = require('path');
const { JSDOM } = require('jsdom');
const { createMockServer } = require('./mock-server');
const { ZaLehaClient, parseAddress } = require('../app/client');

let passed = 0;
function ok(name, cond) {
  assert.ok(cond, name);
  passed += 1;
  console.log(`  PASS ${name}`);
}
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

async function main() {
  const server = createMockServer();
  await new Promise((r) => server.listen(0, '127.0.0.1', r));
  const port = server.address().port;

  // Stub of the Electron preload bridge, backed by the real client + mock.
  let client = null;
  let eventCb = null;
  let statusCb = null;
  let stopEvents = null;
  const state = { status: 'unpaired', paired: false, host: null, port: null, deviceName: 'PC test', version: '1.0.0', lastAcc: null };
  const bridge = {
    getState: async () => ({ ...state }),
    pair: async (address, code, deviceName) => {
      const { host, port: p } = parseAddress(address);
      client = new ZaLehaClient({ host, port: p });
      await client.pair(code, deviceName);
      state.paired = true; state.host = host; state.port = p; state.status = 'connected';
      stopEvents = client.events(
        (e) => eventCb && eventCb(e),
        (s) => statusCb && statusCb({ status: s === 'connected' ? 'connected' : s })
      );
      return { ok: true, host, port: p };
    },
    unpair: async () => { state.paired = false; if (stopEvents) stopEvents(); return { ok: true }; },
    reconnect: async () => ({ status: state.status }),
    setLastAcc: async () => ({ ok: true }),
    accounts: () => client.accounts(),
    conversations: (acc, opts) => client.conversations(acc, opts),
    messages: (acc, conv, opts) => client.messages(acc, conv, opts),
    send: (acc, conv, text, replyTo) => client.send(acc, conv, text, replyTo),
    read: (acc, conv) => client.read(acc, conv),
    typing: (acc, conv) => client.typing(acc, conv),
    media: async (acc, id, thumb) => {
      const { bytes, mime } = await client.media(acc, id, thumb);
      return `data:${mime};base64,${bytes.toString('base64')}`;
    },
    openExternal: async () => ({ ok: true }),
    onEvent: (cb) => { eventCb = cb; },
    onStatus: (cb) => { statusCb = cb; },
  };

  const html = fs.readFileSync(path.join(__dirname, '..', 'app', 'index.html'), 'utf8');
  const dom = new JSDOM(html, { url: 'file:///index.html', runScripts: 'outside-only', pretendToBeVisual: true });
  dom.window.zaleha = bridge;
  const rendererSrc = fs.readFileSync(path.join(__dirname, '..', 'app', 'renderer.js'), 'utf8');
  dom.window.eval(rendererSrc);
  const doc = dom.window.document;
  await sleep(200);

  ok('pairing screen renders', doc.body.textContent.includes('Ghép nối') && doc.body.textContent.includes('by Le Ha'));
  const inputs = doc.querySelectorAll('.pair-card input');
  ok('pairing inputs present', inputs.length === 3);
  inputs[0].value = `127.0.0.1:${port}`;
  inputs[1].value = server.pairCode;
  doc.querySelector('.pair-btn').click();
  await sleep(800);

  ok('after pairing, conversation list renders', doc.body.textContent.includes('Nguyễn Văn A') && doc.body.textContent.includes('Nhóm công việc'));
  ok('unread badge renders', [...doc.querySelectorAll('.badge')].some((b) => b.textContent === '2'));
  ok('account rail renders', doc.querySelectorAll('.rail-acc').length === 2);

  const convItem = [...doc.querySelectorAll('.conv-item')].find((n) => n.textContent.includes('Nguyễn Văn A'));
  convItem.click();
  await sleep(600);
  ok('chat history renders oldest-first', doc.body.textContent.includes('Anh ơi báo giá giúp em'));
  const bubbles = [...doc.querySelectorAll('.bubble')].map((b) => b.textContent);
  ok('message order preserved', bubbles[0].includes('báo giá') && bubbles[bubbles.length - 1].includes('mai em gửi'));

  const ta = doc.querySelector('.composer textarea');
  ok('composer enabled when connected', !!ta && !ta.disabled);
  ta.value = 'Gửi từ test giao diện';
  ta.dispatchEvent(new dom.window.KeyboardEvent('keydown', { key: 'Enter', bubbles: true }));
  await sleep(600);
  ok('sent message appears in chat', doc.body.textContent.includes('Gửi từ test giao diện'));
  const after = await client.messages('acc1', 'u_111', { limit: 50 });
  ok('sent message reached phone API', after.messages.some((m) => m.body === 'Gửi từ test giao diện'));

  server.simulateIncoming('acc1', 'u_111', 'Tin realtime tới máy tính');
  await sleep(600);
  ok('realtime incoming renders without reload', doc.body.textContent.includes('Tin realtime tới máy tính'));

  // XSS guard: message HTML must render as text.
  server.simulateIncoming('acc1', 'u_111', '<script>alert(1)</script><b>bold</b>');
  await sleep(600);
  ok('message HTML is escaped (no injected elements)', !doc.querySelector('.msgs script') && !doc.querySelector('.msgs b'));
  ok('escaped text still visible', doc.body.textContent.includes('<b>bold</b>'));

  if (stopEvents) stopEvents();
  server.close();
  dom.window.close();
  console.log(`\nALL ${passed} RENDERER CHECKS PASSED`);
}

main().catch((e) => {
  console.error('FAILED:', e);
  process.exit(1);
});
