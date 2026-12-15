'use strict';
/**
 * Mock of the phone-side ZaLEHA Desktop LAN server (same API as
 * DesktopServer.kt) for protocol tests and UI development without a phone.
 *   node test/mock-server.js [port]     pairing code is printed (123456)
 * This is test tooling only; it is NOT shipped inside the .exe.
 */
const http = require('http');
const crypto = require('crypto');

const PAIR_CODE = '123456';
// 1x1 blue PNG
const PNG = Buffer.from(
  'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8Xw8AAwMCAO+ip1sAAAAASUVORK5CYII=',
  'base64'
);

function createMockServer() {
  const devices = new Map(); // tokenHash -> {id, name}
  const sseClients = new Set();
  let pairTries = 0;
  let seq = 1000;

  const accounts = [
    { id: 'acc1', name: 'Lê Hà', label: 'Lê Hà', avatar: '', state: 2, unread: 3, locked: false, active: true, broken: false, muted: false },
    { id: 'acc2', name: 'Shop', label: 'Shop', avatar: '', state: 2, unread: 0, locked: true, active: false, broken: false, muted: false },
  ];
  const convs = {
    acc1: [
      { id: 'u_111', kind: 0, title: 'Nguyễn Văn A', avatar: '', lastTs: 1734230000000, lastPreview: 'Ok anh, mai em gửi', unread: 2, pinned: true, muted: false, folder: 1 },
      { id: 'g_222', kind: 1, title: 'Nhóm công việc', avatar: '', lastTs: 1734220000000, lastPreview: 'Hà: đã xong báo cáo', unread: 1, pinned: false, muted: false, folder: 1 },
      { id: 'u_333', kind: 0, title: 'Trần Thị B', avatar: '', lastTs: 1734210000000, lastPreview: '[Ảnh]', unread: 0, pinned: false, muted: true, folder: 1 },
    ],
    acc2: [],
  };
  const msgs = {
    'acc1/u_111': [
      { id: 'm1', rowid: 1, conv: 'u_111', sender: '111', senderName: 'Nguyễn Văn A', senderAvatar: '', ts: 1734229000000, kind: 0, body: 'Anh ơi báo giá giúp em', status: 2, recalled: 0, mine: false, pinned: false },
      { id: 'm2', rowid: 2, conv: 'u_111', sender: 'me', senderName: 'Lê Hà', senderAvatar: '', ts: 1734229500000, kind: 0, body: 'Ok em, để anh kiểm tra', status: 2, recalled: 0, mine: true, pinned: false },
      { id: 'm3', rowid: 3, conv: 'u_111', sender: '111', senderName: 'Nguyễn Văn A', senderAvatar: '', ts: 1734230000000, kind: 0, body: 'Ok anh, mai em gửi', status: 2, recalled: 0, mine: false, pinned: false },
    ],
    'acc1/g_222': [
      { id: 'm4', rowid: 4, conv: 'g_222', sender: '999', senderName: 'Minh', senderAvatar: '', ts: 1734220000000, kind: 1, body: '', status: 2, recalled: 0, mine: false, pinned: false, attach: { items: [{ id: 'img1', w: 800, h: 600 }] } },
    ],
    'acc1/u_333': [],
  };

  function broadcast(obj) {
    const frame = `data: ${JSON.stringify(obj)}\n\n`;
    for (const res of sseClients) { try { res.write(frame); } catch { /* gone */ } }
  }

  function json(res, code, obj) {
    const data = Buffer.from(JSON.stringify(obj));
    res.writeHead(code, { 'Content-Type': 'application/json; charset=utf-8', 'Content-Length': data.length, Connection: 'close' });
    res.end(data);
  }
  const err = (res, code, msg) => json(res, code, { error: msg });
  const sha = (s) => crypto.createHash('sha256').update(s).digest('hex');

  const server = http.createServer((req, res) => {
    const url = new URL(req.url, 'http://localhost');
    const path = url.pathname;
    const q = Object.fromEntries(url.searchParams);
    let body = '';
    req.on('data', (c) => { body += c; if (body.length > 65536) req.destroy(); });
    req.on('end', () => {
      const token = req.headers['x-zaleha-token'] || q.token;
      const device = token ? devices.get(sha(token)) : null;
      const parseBody = () => { try { return JSON.parse(body || '{}'); } catch { return null; } };
      const locked = (acc) => accounts.find((a) => a.id === acc)?.locked;

      if (req.method === 'GET' && path === '/api/ping') {
        return json(res, 200, { app: 'ZaLEHA', api: 1, version: 'mock', paired: !!device, serverTime: Date.now() });
      }
      if (req.method === 'POST' && path === '/api/pair') {
        const b = parseBody();
        if (!b) return err(res, 400, 'Dữ liệu không hợp lệ');
        if (b.code !== PAIR_CODE || pairTries >= 5) {
          pairTries += 1;
          return err(res, 403, 'Mã ghép nối sai hoặc đã hết hạn');
        }
        pairTries = 0;
        const tok = crypto.randomBytes(32).toString('hex');
        const id = crypto.randomBytes(8).toString('hex');
        devices.set(sha(tok), { id, name: b.deviceName || 'Máy tính' });
        return json(res, 200, { token: tok, deviceId: id, app: 'ZaLEHA', api: 1, version: 'mock' });
      }
      if (!device) return err(res, 401, 'Chưa ghép nối hoặc mã đã bị thu hồi');

      if (req.method === 'GET' && path === '/api/accounts') {
        return json(res, 200, { accounts, active: 'acc1' });
      }
      if (req.method === 'GET' && path === '/api/conversations') {
        if (!q.acc) return err(res, 400, 'Thiếu acc');
        if (locked(q.acc)) return err(res, 423, 'Tài khoản đang khoá trên điện thoại');
        let list = (convs[q.acc] || []).slice();
        if (q.q) list = list.filter((c) => c.title.toLowerCase().includes(q.q.toLowerCase()));
        const offset = parseInt(q.offset || '0', 10);
        const limit = parseInt(q.limit || '100', 10);
        const page = list.slice(offset, offset + limit);
        return json(res, 200, { conversations: page, hasMore: page.length >= limit && offset + limit < list.length });
      }
      if (req.method === 'GET' && path === '/api/messages') {
        if (!q.acc || !q.conv) return err(res, 400, 'Thiếu acc/conv');
        if (locked(q.acc)) return err(res, 423, 'Tài khoản đang khoá trên điện thoại');
        const limit = parseInt(q.limit || '50', 10);
        let list = (msgs[`${q.acc}/${q.conv}`] || []).slice(); // oldest-first store
        if (q.before) list = list.filter((m) => m.ts < Number(q.before) || (m.ts === Number(q.before) && m.rowid < Number(q.beforeRow || 0)));
        const page = list.slice(-limit);
        return json(res, 200, { messages: page, hasMore: list.length > page.length });
      }
      if (req.method === 'POST' && path === '/api/send') {
        const b = parseBody();
        if (!b || !b.acc || !b.conv || !String(b.text || '').trim()) return err(res, 400, 'Thiếu acc/conv/text');
        if (locked(b.acc)) return err(res, 423, 'Tài khoản đang khoá trên điện thoại');
        seq += 1;
        const msg = {
          id: `m${seq}`, rowid: seq, conv: b.conv, sender: 'me', senderName: 'Lê Hà',
          senderAvatar: '', ts: Date.now(), kind: 0, body: b.text, status: 1,
          recalled: 0, mine: true, pinned: false,
        };
        (msgs[`${b.acc}/${b.conv}`] ||= []).push(msg);
        const conv = (convs[b.acc] || []).find((c) => c.id === b.conv);
        if (conv) { conv.lastPreview = b.text; conv.lastTs = msg.ts; }
        broadcast({ type: 'message', acc: b.acc, conv: b.conv, msg });
        return json(res, 200, { message: msg });
      }
      if (req.method === 'POST' && (path === '/api/read' || path === '/api/typing')) {
        const b = parseBody();
        if (!b || !b.acc || !b.conv) return err(res, 400, 'Thiếu acc/conv');
        if (path === '/api/read') {
          const conv = (convs[b.acc] || []).find((c) => c.id === b.conv);
          if (conv) conv.unread = 0;
          broadcast({ type: 'unread', acc: b.acc, conv: b.conv });
        }
        return json(res, 200, { ok: true });
      }
      if (req.method === 'GET' && path === '/api/media') {
        if (!q.acc || !q.id) return err(res, 400, 'Thiếu acc/id');
        if (locked(q.acc)) return err(res, 423, 'Tài khoản đang khoá trên điện thoại');
        if (q.id === 'missing') return err(res, 404, 'Không có ảnh/tệp này');
        res.writeHead(200, { 'Content-Type': 'image/png', 'Content-Length': PNG.length, Connection: 'close' });
        return res.end(PNG);
      }
      if (req.method === 'GET' && path === '/api/events') {
        res.writeHead(200, { 'Content-Type': 'text/event-stream; charset=utf-8', 'Cache-Control': 'no-cache', Connection: 'keep-alive' });
        res.write(': connected\n\n');
        res.write(`data: ${JSON.stringify({ type: 'connected', serverTime: Date.now() })}\n\n`);
        sseClients.add(res);
        const hb = setInterval(() => { try { res.write(': ping\n\n'); } catch { /* gone */ } }, 25000);
        res.on('close', () => { clearInterval(hb); sseClients.delete(res); });
        return;
      }
      return err(res, 404, 'Không có đường dẫn này');
    });
  });

  // Test hooks: simulate an incoming message / revoke all devices.
  server.simulateIncoming = (acc, conv, text, senderName = 'Nguyễn Văn A') => {
    seq += 1;
    const msg = {
      id: `m${seq}`, rowid: seq, conv, sender: '111', senderName, senderAvatar: '',
      ts: Date.now(), kind: 0, body: text, status: 2, recalled: 0, mine: false, pinned: false,
    };
    (msgs[`${acc}/${conv}`] ||= []).push(msg);
    const c = (convs[acc] || []).find((x) => x.id === conv);
    if (c) { c.lastPreview = text; c.lastTs = msg.ts; c.unread += 1; }
    broadcast({ type: 'message', acc, conv, msg });
    return msg;
  };
  server.revokeAll = () => {
    devices.clear();
    for (const res of sseClients) { try { res.end(); } catch { /* gone */ } }
    sseClients.clear();
  };
  server.pairCode = PAIR_CODE;
  return server;
}

if (require.main === module) {
  const port = parseInt(process.argv[2] || '20118', 10);
  const server = createMockServer();
  server.listen(port, '0.0.0.0', () => {
    console.log(`Mock ZaLEHA phone server on :${port} — pairing code ${PAIR_CODE}`);
  });
}

module.exports = { createMockServer, PAIR_CODE };
