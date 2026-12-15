'use strict';
/**
 * ZaLEHA Desktop (by Le Ha) — Windows companion for ZaLEHA on the phone.
 * The phone holds the Zalo session and serves a LAN API + SSE; this app
 * pairs with it once and then auto-reconnects on every launch.
 * All network I/O lives here (main process); the renderer is pure UI.
 */
const { app, BrowserWindow, ipcMain, shell } = require('electron');
const fs = require('fs');
const os = require('os');
const path = require('path');
const { ZaLehaClient, parseAddress } = require('./client');

app.setName('ZaLEHA Desktop');

let win = null;
let client = null;
let stopEvents = null;
let status = 'unpaired'; // unpaired | connecting | connected | offline | unauthorized
let reconnectTimer = null;
const mediaCache = new Map(); // key -> dataUrl (bounded)

function configPath() {
  return path.join(app.getPath('userData'), 'zaleha-desktop.json');
}
function loadConfig() {
  try {
    return JSON.parse(fs.readFileSync(configPath(), 'utf8'));
  } catch {
    return null;
  }
}
function saveConfig(cfg) {
  try {
    fs.mkdirSync(path.dirname(configPath()), { recursive: true });
    fs.writeFileSync(configPath(), JSON.stringify(cfg, null, 2), { mode: 0o600 });
  } catch (e) {
    console.error('saveConfig failed:', e.message);
  }
}
let config = null; // {host, port, token, deviceId, deviceName, lastAcc}

function setStatus(next, detail) {
  status = next;
  if (win && !win.isDestroyed()) {
    win.webContents.send('zaleha:status', { status: next, detail: detail || null });
  }
}

function startEvents() {
  if (!client) return;
  if (stopEvents) stopEvents();
  stopEvents = client.events(
    (event) => {
      if (win && !win.isDestroyed()) win.webContents.send('zaleha:event', event);
    },
    (s) => {
      if (s === 'connected') setStatus('connected');
      else if (s === 'unauthorized') setStatus('unauthorized');
      else if (status === 'connected') setStatus('offline');
    }
  );
}

/** Connect to the last paired phone (default on launch) with retry. */
async function connect() {
  if (!config || !config.token) {
    setStatus('unpaired');
    return;
  }
  client = new ZaLehaClient({ host: config.host, port: config.port, token: config.token });
  setStatus('connecting');
  try {
    const ping = await client.ping();
    if (ping.app !== 'ZaLEHA') throw new Error('Địa chỉ này không phải điện thoại ZaLEHA');
    if (!ping.paired) {
      setStatus('unauthorized');
      return;
    }
    startEvents();
  } catch (e) {
    setStatus('offline', e.message);
    scheduleReconnect();
  }
}

function scheduleReconnect() {
  if (reconnectTimer) return;
  reconnectTimer = setTimeout(() => {
    reconnectTimer = null;
    if (config && config.token && status !== 'connected' && status !== 'unauthorized') connect();
  }, 8000);
}

function createWindow() {
  win = new BrowserWindow({
    width: 1180,
    height: 760,
    minWidth: 920,
    minHeight: 600,
    title: 'ZaLEHA Desktop',
    autoHideMenuBar: true,
    backgroundColor: '#e9edf2',
    webPreferences: {
      preload: path.join(__dirname, 'preload.js'),
      contextIsolation: true,
      nodeIntegration: false,
      sandbox: true,
    },
  });
  win.loadFile(path.join(__dirname, 'index.html'));
  win.webContents.setWindowOpenHandler(({ url }) => {
    if (/^https?:\/\//i.test(url)) shell.openExternal(url);
    return { action: 'deny' };
  });
  win.on('closed', () => { win = null; });
}

const gotLock = app.requestSingleInstanceLock();
if (!gotLock) {
  app.quit();
} else {
  app.on('second-instance', () => {
    if (win) { if (win.isMinimized()) win.restore(); win.focus(); }
  });
  app.whenReady().then(() => {
    config = loadConfig();
    createWindow();
    connect(); // auto-reconnect to last paired phone by default
    app.on('activate', () => {
      if (BrowserWindow.getAllWindows().length === 0) createWindow();
    });
  });
  app.on('window-all-closed', () => app.quit());
}

// --------------------------------------------------------------------- IPC

function requireClient() {
  if (!client || !config || !config.token) throw new Error('Chưa ghép nối với điện thoại');
  return client;
}

ipcMain.handle('zaleha:getState', () => ({
  status,
  paired: !!(config && config.token),
  host: config ? config.host : null,
  port: config ? config.port : null,
  deviceName: (config && config.deviceName) || os.hostname(),
  lastAcc: config ? config.lastAcc || null : null,
  version: app.getVersion(),
}));

ipcMain.handle('zaleha:pair', async (_e, { address, code, deviceName }) => {
  const { host, port } = parseAddress(address);
  const name = String(deviceName || os.hostname()).trim().slice(0, 60) || os.hostname();
  const c = new ZaLehaClient({ host, port });
  const ping = await c.ping();
  if (ping.app !== 'ZaLEHA') throw new Error('Địa chỉ này không phải điện thoại ZaLEHA');
  const paired = await c.pair(String(code || '').trim(), name);
  config = { host, port, token: paired.token, deviceId: paired.deviceId, deviceName: name, lastAcc: null };
  saveConfig(config);
  mediaCache.clear();
  client = c;
  startEvents();
  setStatus('connected');
  return { ok: true, host, port };
});

ipcMain.handle('zaleha:unpair', () => {
  if (stopEvents) stopEvents();
  stopEvents = null;
  client = null;
  config = null;
  mediaCache.clear();
  try { fs.unlinkSync(configPath()); } catch { /* already gone */ }
  setStatus('unpaired');
  return { ok: true };
});

ipcMain.handle('zaleha:reconnect', async () => {
  await connect();
  return { status };
});

ipcMain.handle('zaleha:setLastAcc', (_e, acc) => {
  if (config) {
    config.lastAcc = acc;
    saveConfig(config);
  }
  return { ok: true };
});

ipcMain.handle('zaleha:accounts', () => requireClient().accounts());
ipcMain.handle('zaleha:conversations', (_e, acc, opts) => requireClient().conversations(acc, opts || {}));
ipcMain.handle('zaleha:messages', (_e, acc, conv, opts) => requireClient().messages(acc, conv, opts || {}));
ipcMain.handle('zaleha:send', (_e, acc, conv, text, replyTo) => requireClient().send(acc, conv, text, replyTo));
ipcMain.handle('zaleha:read', (_e, acc, conv) => requireClient().read(acc, conv).catch(() => null));
ipcMain.handle('zaleha:typing', (_e, acc, conv) => requireClient().typing(acc, conv));

ipcMain.handle('zaleha:media', async (_e, acc, id, thumb) => {
  const key = `${acc}|${id}|${thumb ? 1 : 0}`;
  if (mediaCache.has(key)) return mediaCache.get(key);
  const { bytes, mime } = await requireClient().media(acc, id, thumb !== false);
  if (bytes.length > 12 * 1024 * 1024) throw new Error('Ảnh/tệp quá lớn để hiển thị');
  const dataUrl = `data:${mime};base64,${bytes.toString('base64')}`;
  if (mediaCache.size > 300) mediaCache.delete(mediaCache.keys().next().value);
  mediaCache.set(key, dataUrl);
  return dataUrl;
});

ipcMain.handle('zaleha:openExternal', (_e, url) => {
  if (/^https?:\/\//i.test(String(url || ''))) shell.openExternal(url);
  return { ok: true };
});
