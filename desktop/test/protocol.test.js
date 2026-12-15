'use strict';
/**
 * Protocol test: runs the real desktop client (app/client.js — the same code
 * the .exe main process uses) against a mock of the phone server
 * (test/mock-server.js, same API as DesktopServer.kt).
 *   node test/protocol.test.js
 */
const assert = require('assert');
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
  // parseAddress
  ok('parseAddress bare IP gets default port', parseAddress('192.168.1.5').port === 20118);
  ok('parseAddress IP:port', parseAddress('192.168.1.5:20118').host === '192.168.1.5');
  ok('parseAddress strips scheme/path', parseAddress('http://192.168.1.5:20118/').port === 20118);
  assert.throws(() => parseAddress(''), /Chưa nhập/);
  ok('parseAddress rejects empty', true);

  const server = createMockServer();
  await new Promise((r) => server.listen(0, '127.0.0.1', r));
  const port = server.address().port;
  console.log(`mock phone server on 127.0.0.1:${port}, pair code ${server.pairCode}`);

  const client = new ZaLehaClient({ host: '127.0.0.1', port });

  const ping0 = await client.ping();
  ok('ping identifies ZaLEHA, not paired yet', ping0.app === 'ZaLEHA' && ping0.paired === false);

  await assert.rejects(() => client.accounts(), (e) => e.status === 401);
  ok('unauthenticated /api/accounts -> 401', true);

  await assert.rejects(() => client.pair('000000', 'PC test'), (e) => e.status === 403);
  ok('wrong pairing code -> 403', true);

  const paired = await client.pair(server.pairCode, 'PC test');
  ok('pairing issues a 64-hex token', /^[0-9a-f]{64}$/.test(paired.token));
  ok('client stores token', client.token === paired.token);

  const ping1 = await client.ping();
  ok('ping now paired=true', ping1.paired === true);

  const { accounts, active } = await client.accounts();
  ok('accounts list + active', accounts.length === 2 && active === 'acc1');
  ok('locked account flagged, no phone field', accounts[1].locked === true && !('phone' in accounts[0]));

  await assert.rejects(() => client.conversations('acc2'), (e) => e.status === 423);
  ok('locked account conversations -> 423', true);

  const { conversations } = await client.conversations('acc1');
  ok('conversations with unread/pinned', conversations.length === 3 && conversations[0].unread === 2 && conversations[0].pinned);
  const searched = await client.conversations('acc1', { q: 'nhóm' });
  ok('conversation search', searched.conversations.length === 1 && searched.conversations[0].id === 'g_222');

  const page = await client.messages('acc1', 'u_111', { limit: 2 });
  ok('messages oldest-first page', page.messages.length === 2 && page.messages[0].id === 'm2' && page.messages[1].id === 'm3');
  ok('hasMore when older exist', page.hasMore === true);
  const older = await client.messages('acc1', 'u_111', { before: page.messages[0].ts, beforeRow: page.messages[0].rowid, limit: 50 });
  ok('paging older via before/beforeRow', older.messages.length === 1 && older.messages[0].id === 'm1' && older.hasMore === false);

  // SSE realtime: connect, then send + simulate incoming.
  const events = [];
  const statuses = [];
  const stop = client.events((e) => events.push(e), (s) => statuses.push(s));
  await sleep(300);
  ok('SSE connected status', statuses.includes('connected'));
  ok('SSE connected event', events.some((e) => e.type === 'connected'));

  const sent = await client.send('acc1', 'u_111', 'Tin từ máy tính');
  ok('send returns message', sent.message.body === 'Tin từ máy tính' && sent.message.mine === true);
  await sleep(300);
  ok('SSE echoes sent message (dedupe by id on client)', events.some((e) => e.type === 'message' && e.msg.id === sent.message.id));

  server.simulateIncoming('acc1', 'u_111', 'Tin mới từ bạn bè');
  await sleep(300);
  const incoming = events.find((e) => e.type === 'message' && e.msg.body === 'Tin mới từ bạn bè');
  ok('SSE delivers incoming realtime message', !!incoming && incoming.acc === 'acc1' && incoming.conv === 'u_111');

  const after = await client.messages('acc1', 'u_111', { limit: 50 });
  ok('history includes sent + incoming', after.messages.some((m) => m.id === sent.message.id) && after.messages.some((m) => m.id === incoming.msg.id));

  await client.read('acc1', 'u_111');
  const convsAfter = await client.conversations('acc1');
  ok('read clears unread', convsAfter.conversations.find((c) => c.id === 'u_111').unread === 0);

  const media = await client.media('acc1', 'img1', true);
  ok('media returns PNG bytes + mime', media.mime === 'image/png' && media.bytes[0] === 0x89 && media.bytes[1] === 0x50);
  await assert.rejects(() => client.media('acc1', 'missing'), (e) => e.status === 404);
  ok('missing media -> 404', true);

  // Revoke on the phone: token dies, SSE reports unauthorized on reconnect.
  server.revokeAll();
  await sleep(300);
  await assert.rejects(() => client.accounts(), (e) => e.status === 401);
  ok('after revoke, API -> 401', true);
  await sleep(2500); // SSE reconnect attempt hits 401
  ok('SSE reports unauthorized after revoke', statuses.includes('unauthorized'));
  stop();

  server.close();
  console.log(`\nALL ${passed} PROTOCOL CHECKS PASSED`);
}

main().catch((e) => {
  console.error('FAILED:', e);
  process.exit(1);
});
