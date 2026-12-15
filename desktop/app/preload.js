'use strict';
const { contextBridge, ipcRenderer } = require('electron');

contextBridge.exposeInMainWorld('zaleha', {
  getState: () => ipcRenderer.invoke('zaleha:getState'),
  pair: (address, code, deviceName) => ipcRenderer.invoke('zaleha:pair', { address, code, deviceName }),
  unpair: () => ipcRenderer.invoke('zaleha:unpair'),
  reconnect: () => ipcRenderer.invoke('zaleha:reconnect'),
  setLastAcc: (acc) => ipcRenderer.invoke('zaleha:setLastAcc', acc),
  accounts: () => ipcRenderer.invoke('zaleha:accounts'),
  conversations: (acc, opts) => ipcRenderer.invoke('zaleha:conversations', acc, opts),
  messages: (acc, conv, opts) => ipcRenderer.invoke('zaleha:messages', acc, conv, opts),
  send: (acc, conv, text, replyTo) => ipcRenderer.invoke('zaleha:send', acc, conv, text, replyTo),
  read: (acc, conv) => ipcRenderer.invoke('zaleha:read', acc, conv),
  typing: (acc, conv) => ipcRenderer.invoke('zaleha:typing', acc, conv),
  media: (acc, id, thumb) => ipcRenderer.invoke('zaleha:media', acc, id, thumb),
  openExternal: (url) => ipcRenderer.invoke('zaleha:openExternal', url),
  onEvent: (cb) => ipcRenderer.on('zaleha:event', (_e, event) => cb(event)),
  onStatus: (cb) => ipcRenderer.on('zaleha:status', (_e, s) => cb(s)),
});
