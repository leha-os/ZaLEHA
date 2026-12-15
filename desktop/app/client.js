'use strict';
/**
 * ZaLEHA Desktop API client — talks to the LAN server inside ZaLEHA on the
 * phone (see desktop/API.md). Used by the Electron main process and by the
 * protocol test (test/protocol.test.js) unchanged.
 *
 * The phone holds the Zalo session; this client never logs in to Zalo.
 */
const DEFAULT_PORT = 20118;

class ApiError extends Error {
  constructor(status, message) {
    super(message || `HTTP ${status}`);
    this.status = status;
  }
}

/** "192.168.1.5", "192.168.1.5:20118", "http://192.168.1.5:20118/" -> {host, port} */
function parseAddress(input) {
  let s = String(input || '').trim();
  if (!s) throw new Error('Chưa nhập địa chỉ điện thoại');
  s = s.replace(/^https?:\/\//i, '').replace(/\/.*$/, '');
  const m = s.match(/^([A-Za-z0-9.\-]+)(?::(\d{1,5}))?$/);
  if (!m) throw new Error('Địa chỉ không hợp lệ, ví dụ: 192.168.1.5:20118');
  const port = m[2] ? parseInt(m[2], 10) : DEFAULT_PORT;
  if (port < 1 || port > 65535) throw new Error('Cổng không hợp lệ');
  return { host: m[1], port };
}

class ZaLehaClient {
  constructor({ host, port = DEFAULT_PORT, token = null, fetchImpl = null } = {}) {
    this.host = host;
    this.port = port;
    this.token = token;
    this.fetch = fetchImpl || globalThis.fetch;
    if (!this.fetch) throw new Error('fetch is not available');
    this._sseAbort = null;
  }

  get base() {
    return `http://${this.host}:${this.port}`;
  }

  async _json(method, path, body, { auth = true, timeoutMs = 15000 } = {}) {
    const headers = { 'Content-Type': 'application/json' };
    if (auth && this.token) headers['X-ZaLEHA-Token'] = this.token;
    let res;
    try {
      res = await this.fetch(this.base + path, {
        method,
        headers,
        body: body === undefined ? undefined : JSON.stringify(body),
        signal: AbortSignal.timeout(timeoutMs),
      });
    } catch (e) {
      const err = new ApiError(0, 'Không kết nối được tới điện thoại (kiểm tra cùng Wi-Fi và công tắc đồng bộ)');
      err.cause = e;
      throw err;
    }
    const text = await res.text();
    let data = null;
    try { data = text ? JSON.parse(text) : null; } catch { /* keep null */ }
    if (!res.ok) {
      throw new ApiError(res.status, (data && data.error) || `Điện thoại trả lỗi ${res.status}`);
    }
    return data;
  }

  ping() {
    return this._json('GET', '/api/ping', undefined, { timeoutMs: 6000 });
  }

  /** Pair with the 6-digit code shown on the phone. Stores the issued token. */
  async pair(code, deviceName) {
    const data = await this._json('POST', '/api/pair', { code, deviceName }, { auth: false });
    this.token = data.token;
    return data;
  }

  accounts() {
    return this._json('GET', '/api/accounts');
  }

  conversations(acc, { q = '', offset = 0, limit = 100 } = {}) {
    const p = new URLSearchParams({ acc, q, offset: String(offset), limit: String(limit) });
    return this._json('GET', `/api/conversations?${p}`);
  }

  /** Messages oldest-first. Page older with before=<oldest ts>&beforeRow=<rowid>. */
  messages(acc, conv, { before = null, beforeRow = null, limit = 50 } = {}) {
    const p = new URLSearchParams({ acc, conv, limit: String(limit) });
    if (before != null) p.set('before', String(before));
    if (beforeRow != null) p.set('beforeRow', String(beforeRow));
    return this._json('GET', `/api/messages?${p}`);
  }

  send(acc, conv, text, replyTo = null) {
    return this._json('POST', '/api/send', { acc, conv, text, replyTo: replyTo || undefined });
  }

  read(acc, conv) {
    return this._json('POST', '/api/read', { acc, conv });
  }

  typing(acc, conv) {
    return this._json('POST', '/api/typing', { acc, conv }, { timeoutMs: 5000 }).catch(() => null);
  }

  /** Image/file bytes from the phone (avatars: id = avatar URL). */
  async media(acc, id, thumb = true) {
    const p = new URLSearchParams({ acc, id, thumb: thumb ? '1' : '0' });
    let res;
    try {
      res = await this.fetch(`${this.base}/api/media?${p}`, {
        headers: this.token ? { 'X-ZaLEHA-Token': this.token } : {},
        signal: AbortSignal.timeout(30000),
      });
    } catch (e) {
      const err = new ApiError(0, 'Không tải được ảnh từ điện thoại');
      err.cause = e;
      throw err;
    }
    if (!res.ok) throw new ApiError(res.status, `Không tải được ảnh (${res.status})`);
    const buf = Buffer.from(await res.arrayBuffer());
    return { bytes: buf, mime: res.headers.get('content-type') || 'image/jpeg' };
  }

  /**
   * SSE realtime stream with auto-reconnect.
   * onEvent(obj) for each event, onStatus('connected'|'reconnecting'|'unauthorized', detail).
   * Returns a stop() function.
   */
  events(onEvent, onStatus = () => {}) {
    let stopped = false;
    let attempt = 0;
    const run = async () => {
      while (!stopped) {
        const abort = new AbortController();
        this._sseAbort = abort;
        try {
          const res = await this.fetch(`${this.base}/api/events`, {
            headers: this.token ? { 'X-ZaLEHA-Token': this.token } : {},
            signal: abort.signal,
          });
          if (res.status === 401 || res.status === 403) {
            onStatus('unauthorized', res.status);
            return;
          }
          if (!res.ok || !res.body) throw new ApiError(res.status, 'SSE lỗi');
          attempt = 0;
          onStatus('connected');
          const reader = res.body.getReader();
          const decoder = new TextDecoder();
          let buf = '';
          for (;;) {
            const { done, value } = await reader.read();
            if (done) break;
            buf += decoder.decode(value, { stream: true });
            let idx;
            while ((idx = buf.indexOf('\n\n')) >= 0) {
              const frame = buf.slice(0, idx);
              buf = buf.slice(idx + 2);
              for (const line of frame.split('\n')) {
                if (line.startsWith('data:')) {
                  try { onEvent(JSON.parse(line.slice(5).trim())); } catch { /* skip bad frame */ }
                }
              }
            }
          }
          if (!stopped) onStatus('reconnecting');
        } catch (e) {
          if (stopped || abort.signal.aborted) return;
          onStatus('reconnecting', e && e.message);
        }
        if (stopped) return;
        attempt += 1;
        const delay = Math.min(15000, 1000 * 2 ** Math.min(attempt, 4));
        await new Promise((r) => setTimeout(r, delay));
      }
    };
    run();
    return () => {
      stopped = true;
      if (this._sseAbort) this._sseAbort.abort();
    };
  }
}

module.exports = { ZaLehaClient, ApiError, parseAddress, DEFAULT_PORT };
