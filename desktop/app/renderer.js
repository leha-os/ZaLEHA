'use strict';
/* ZaLEHA Desktop renderer — Zalo-PC-like UI over the phone LAN API.
   All message text is inserted via textContent (never innerHTML). */

const $ = (sel, root) => (root || document).querySelector(sel);
const appEl = document.getElementById('app');
const overlayEl = document.getElementById('overlay');

const S = {
  status: 'unpaired',
  paired: false,
  host: null,
  port: null,
  deviceName: '',
  version: '',
  accounts: [],
  activeAcc: null,
  convs: [],
  convsLoading: false,
  searchQ: '',
  activeConv: null, // conv object
  messages: [],
  hasMoreOlder: false,
  msgsLoading: false,
  typingName: null,
  typingTimer: null,
  menuOpen: false,
  pairError: '',
  pairBusy: false,
};
const avatarCache = new Map(); // acc|url -> dataUrl | 'fail'
const AVATAR_COLORS = ['#0068ff', '#f5533d', '#31a24c', '#8a3ffc', '#e67700', '#0ca678', '#d6336c', '#1971c2'];

function el(tag, cls, text) {
  const n = document.createElement(tag);
  if (cls) n.className = cls;
  if (text != null) n.textContent = text;
  return n;
}
function toast(msg) {
  document.querySelectorAll('.toast').forEach((t) => t.remove());
  const t = el('div', 'toast', msg);
  document.body.appendChild(t);
  setTimeout(() => t.remove(), 4200);
}
function initials(name) {
  const parts = String(name || '?').trim().split(/\s+/).filter(Boolean);
  if (!parts.length) return '?';
  return (parts[parts.length - 1][0] || '?').toUpperCase();
}
function colorFor(seed) {
  let h = 0;
  const s = String(seed || '');
  for (let i = 0; i < s.length; i++) h = (h * 31 + s.charCodeAt(i)) >>> 0;
  return AVATAR_COLORS[h % AVATAR_COLORS.length];
}
function avatarEl(name, seed, url, acc) {
  const a = el('div', 'avatar', initials(name));
  a.style.background = colorFor(seed || name);
  if (url && acc) {
    const key = `${acc}|${url}`;
    const cached = avatarCache.get(key);
    if (cached && cached !== 'fail') {
      const img = el('img'); img.src = cached; img.alt = ''; a.appendChild(img);
    } else if (cached !== 'fail') {
      avatarCache.set(key, 'loading');
      window.zaleha.media(acc, url, true)
        .then((dataUrl) => { avatarCache.set(key, dataUrl); render(); })
        .catch(() => avatarCache.set(key, 'fail'));
    }
  }
  return a;
}
function fmtConvTime(ts) {
  if (!ts) return '';
  const d = new Date(ts);
  const now = new Date();
  const sameDay = d.toDateString() === now.toDateString();
  if (sameDay) return d.toLocaleTimeString('vi-VN', { hour: '2-digit', minute: '2-digit', hour12: false });
  const y = new Date(now); y.setDate(now.getDate() - 1);
  if (d.toDateString() === y.toDateString()) return 'Hôm qua';
  if (d.getFullYear() === now.getFullYear()) return d.toLocaleDateString('vi-VN', { day: '2-digit', month: '2-digit' });
  return d.toLocaleDateString('vi-VN', { day: '2-digit', month: '2-digit', year: 'numeric' });
}
function fmtClock(ts) {
  return new Date(ts).toLocaleTimeString('vi-VN', { hour: '2-digit', minute: '2-digit', hour12: false });
}
function fmtDay(ts) {
  const d = new Date(ts);
  const now = new Date();
  if (d.toDateString() === now.toDateString()) return 'Hôm nay';
  const y = new Date(now); y.setDate(now.getDate() - 1);
  if (d.toDateString() === y.toDateString()) return 'Hôm qua';
  return d.toLocaleDateString('vi-VN', { weekday: 'long', day: '2-digit', month: '2-digit', year: 'numeric' });
}
function activeAccount() {
  return S.accounts.find((a) => a.id === S.activeAcc) || null;
}

// ------------------------------------------------------------------ pairing

function renderPairing() {
  appEl.replaceChildren();
  const wrap = el('div', 'pair-wrap');
  const card = el('div', 'pair-card');
  const logo = el('div', 'pair-logo');
  logo.append(document.createTextNode('ZaLEHA '));
  logo.append(el('span', null, 'Desktop'));
  card.append(logo);
  card.append(el('div', 'pair-sub',
    'Nhắn tin Zalo trên máy tính, đồng bộ realtime với điện thoại ZaLEHA. ' +
    'Điện thoại giữ phiên đăng nhập Zalo — máy tính không đăng nhập Zalo riêng nên không bị đá phiên.'));
  const steps = el('div', 'pair-steps');
  steps.append(el('div', null, '1. Điện thoại và máy tính dùng cùng mạng Wi-Fi.'));
  steps.append(el('div', null, '2. Trên điện thoại: ZaLEHA → Cài đặt → Đồng bộ với máy tính → Bật → Tạo mã ghép nối.'));
  steps.append(el('div', null, '3. Nhập địa chỉ IP và mã 6 số hiện trên điện thoại vào đây.'));
  card.append(steps);

  const addrLabel = el('label', null, 'Địa chỉ điện thoại (IP:cổng)');
  const addr = el('input');
  addr.placeholder = 'Ví dụ: 192.168.1.5:20118';
  addr.value = S.host ? `${S.host}:${S.port}` : '';
  addr.autocomplete = 'off';
  const codeLabel = el('label', null, 'Mã ghép nối 6 số');
  const code = el('input', 'pair-code');
  code.placeholder = '------';
  code.maxLength = 6;
  code.inputMode = 'numeric';
  code.autocomplete = 'one-time-code';
  const nameLabel = el('label', null, 'Tên máy tính này');
  const name = el('input');
  name.value = S.deviceName || '';
  name.placeholder = 'Ví dụ: PC văn phòng';
  const btn = el('button', 'pair-btn', S.pairBusy ? 'Đang ghép nối…' : 'Ghép nối');
  btn.disabled = S.pairBusy;
  const err = el('div', 'pair-error', S.pairError || '');

  async function doPair() {
    S.pairBusy = true; S.pairError = '';
    render();
    try {
      const r = await window.zaleha.pair(addr.value, code.value, name.value);
      S.paired = true; S.host = r.host; S.port = r.port; S.status = 'connected';
      await loadAll();
    } catch (e) {
      S.pairError = cleanErr(e);
    } finally {
      S.pairBusy = false;
      render();
    }
  }
  btn.addEventListener('click', doPair);
  code.addEventListener('keydown', (e) => { if (e.key === 'Enter') doPair(); });
  addr.addEventListener('keydown', (e) => { if (e.key === 'Enter') code.focus(); });

  card.append(addrLabel, addr, codeLabel, code, nameLabel, name, btn, err);
  card.append(el('div', 'pair-foot', `ZaLEHA Desktop ${S.version} · by Le Ha`));
  wrap.append(card);
  appEl.append(wrap);
  if (!addr.value) addr.focus(); else code.focus();
}

function cleanErr(e) {
  return String((e && e.message) || e || 'Có lỗi xảy ra')
    .replace(/^Error invoking remote method '[^']+': (Error: )?/, '');
}

// --------------------------------------------------------------------- main

function render() {
  if (!S.paired) { renderPairing(); return; }
  const prevMsgs = $('.msgs');
  const scrollState = prevMsgs
    ? { top: prevMsgs.scrollTop, bottom: prevMsgs.scrollHeight - prevMsgs.scrollTop - prevMsgs.clientHeight }
    : null;
  const composer = $('.composer textarea');
  const draft = composer ? composer.value : '';
  const search = $('.search');
  const searchFocus = search && document.activeElement === search;
  const composerFocus = composer && document.activeElement === composer;

  appEl.replaceChildren();
  const layout = el('div', 'layout');
  layout.append(renderRail(), renderSidebar(), renderChat());
  appEl.append(layout);
  if (S.menuOpen) appEl.append(renderMenu());

  const newComposer = $('.composer textarea');
  if (newComposer && draft) { newComposer.value = draft; autoGrow(newComposer); }
  if (composerFocus && newComposer) newComposer.focus();
  const newSearch = $('.search');
  if (searchFocus && newSearch) {
    newSearch.focus();
    newSearch.setSelectionRange(newSearch.value.length, newSearch.value.length);
  }
  const msgs = $('.msgs');
  if (msgs) {
    if (scrollState && scrollState.bottom > 140) msgs.scrollTop = scrollState.top;
    else msgs.scrollTop = msgs.scrollHeight;
  }
}

function renderRail() {
  const rail = el('div', 'rail');
  const logo = el('div', 'rail-logo', 'ZaLEHA');
  logo.append(el('small', null, 'by Le Ha'));
  rail.append(logo);
  for (const acc of S.accounts) {
    const b = el('button', 'rail-acc' + (acc.id === S.activeAcc ? ' active' : ''), initials(acc.label || acc.name));
    b.title = `${acc.label || acc.name}${acc.locked ? ' (đang khoá)' : ''}`;
    b.style.background = colorFor(acc.id);
    if (acc.avatar) {
      const key = `${acc.id}|${acc.avatar}`;
      const cached = avatarCache.get(key);
      if (cached && cached !== 'fail' && cached !== 'loading') {
        const img = el('img'); img.src = cached; img.alt = ''; b.replaceChildren(img);
      } else if (!cached) {
        avatarCache.set(key, 'loading');
        window.zaleha.media(acc.id, acc.avatar, true)
          .then((d) => { avatarCache.set(key, d); render(); })
          .catch(() => avatarCache.set(key, 'fail'));
      }
    }
    if (acc.unread > 0) b.append(el('span', 'badge', acc.unread > 99 ? '99+' : String(acc.unread)));
    b.addEventListener('click', () => switchAccount(acc.id));
    rail.append(b);
  }
  rail.append(el('div', 'rail-spacer'));
  const dot = el('div', 'status-dot ' + (S.status === 'connected' ? 'on' : S.status === 'connecting' ? '' : 'off'));
  dot.title = statusText();
  rail.append(dot);
  const gear = el('button', 'rail-btn', '⚙');
  gear.title = 'Cài đặt kết nối';
  gear.addEventListener('click', () => { S.menuOpen = !S.menuOpen; render(); });
  rail.append(gear);
  return rail;
}

function statusText() {
  return {
    connected: 'Đã kết nối với điện thoại',
    connecting: 'Đang kết nối tới điện thoại…',
    offline: 'Mất kết nối — đang tự kết nối lại…',
    unauthorized: 'Điện thoại đã thu hồi ghép nối',
    unpaired: 'Chưa ghép nối',
  }[S.status] || S.status;
}

function renderMenu() {
  const menu = el('div', 'menu');
  menu.append(el('div', 'menu-head',
    `Điện thoại: ${S.host}:${S.port}\n${statusText()}\nZaLEHA Desktop ${S.version} · by Le Ha`));
  const reconnect = el('button', null, 'Kết nối lại ngay');
  reconnect.addEventListener('click', async () => {
    S.menuOpen = false; render();
    await window.zaleha.reconnect().catch(() => null);
    loadAll();
  });
  const unpair = el('button', null, 'Ngắt ghép nối / đổi điện thoại');
  unpair.addEventListener('click', async () => {
    S.menuOpen = false;
    await window.zaleha.unpair();
    S.paired = false; S.accounts = []; S.convs = []; S.activeConv = null; S.messages = [];
    render();
  });
  menu.append(reconnect, unpair);
  return menu;
}

function renderSidebar() {
  const side = el('div', 'sidebar');
  const head = el('div', 'sidebar-head');
  const title = el('div', 'sidebar-title', 'Tin nhắn');
  const acc = activeAccount();
  if (acc) title.append(el('span', 'acc-name', acc.label || acc.name));
  head.append(title);
  const search = el('input', 'search');
  search.placeholder = 'Tìm kiếm hội thoại';
  search.value = S.searchQ;
  let debounce = null;
  search.addEventListener('input', () => {
    S.searchQ = search.value;
    clearTimeout(debounce);
    debounce = setTimeout(loadConvs, 300);
  });
  head.append(search);
  side.append(head);

  if (S.status === 'offline' || S.status === 'connecting') {
    side.append(el('div', 'banner warn', `${statusText()} Kiểm tra điện thoại cùng Wi-Fi và công tắc "Đồng bộ với máy tính" đang bật.`));
  } else if (S.status === 'unauthorized') {
    const b = el('div', 'banner err', 'Điện thoại đã thu hồi máy tính này.');
    const btn = el('button', null, 'Ghép nối lại');
    btn.addEventListener('click', async () => {
      await window.zaleha.unpair();
      S.paired = false; render();
    });
    b.append(btn);
    side.append(b);
  }

  const list = el('div', 'conv-list');
  if (acc && acc.locked) {
    list.append(el('div', 'list-note', 'Tài khoản này đang khoá bằng PIN trên điện thoại.\nMở khoá trên điện thoại để xem tin nhắn tại đây.'));
  } else if (S.convsLoading && !S.convs.length) {
    list.append(el('div', 'list-note', 'Đang tải hội thoại…'));
  } else if (!S.convs.length) {
    list.append(el('div', 'list-note', S.searchQ ? 'Không tìm thấy hội thoại nào.' : 'Chưa có hội thoại nào.'));
  } else {
    for (const conv of S.convs) list.append(renderConvItem(conv));
  }
  side.append(list);
  return side;
}

function renderConvItem(conv) {
  const item = el('div', 'conv-item' + (S.activeConv && S.activeConv.id === conv.id ? ' active' : ''));
  item.append(avatarEl(conv.title, conv.id, conv.avatar, S.activeAcc));
  const main = el('div', 'conv-main');
  const row1 = el('div', 'conv-row1');
  row1.append(el('div', 'conv-title', conv.title || conv.id));
  if (conv.pinned) row1.append(el('span', 'pin-mark', '📌'));
  row1.append(el('div', 'conv-time', fmtConvTime(conv.lastTs)));
  const row2 = el('div', 'conv-row2');
  row2.append(el('div', 'conv-preview' + (conv.unread > 0 ? ' unread' : ''), conv.lastPreview || ''));
  if (conv.muted) row2.append(el('span', 'pin-mark', '🔕'));
  if (conv.unread > 0) row2.append(el('span', 'badge', conv.unread > 99 ? '99+' : String(conv.unread)));
  main.append(row1, row2);
  item.append(main);
  item.addEventListener('click', () => openConv(conv));
  return item;
}

function renderChat() {
  const chat = el('div', 'chat');
  const conv = S.activeConv;
  if (!conv) {
    const empty = el('div', 'chat-empty');
    empty.append(el('div', 'big', 'ZaLEHA Desktop'));
    empty.append(el('div', null, 'Chọn một hội thoại bên trái để bắt đầu nhắn tin.'));
    empty.append(el('div', null, 'Tin nhắn đồng bộ realtime với điện thoại của bạn.'));
    chat.append(empty);
    return chat;
  }
  const head = el('div', 'chat-head');
  head.append(avatarEl(conv.title, conv.id, conv.avatar, S.activeAcc));
  const headText = el('div');
  headText.append(el('div', 'chat-title', conv.title || conv.id));
  headText.append(el('div', 'chat-sub', conv.kind === 1 ? 'Nhóm' : statusText()));
  head.append(headText);
  chat.append(head);

  const msgs = el('div', 'msgs');
  if (S.hasMoreOlder) {
    const older = el('button', 'load-older', S.msgsLoading ? 'Đang tải…' : 'Tải tin cũ hơn');
    older.addEventListener('click', loadOlder);
    msgs.append(older);
  }
  let lastDay = '';
  for (const msg of S.messages) {
    const day = fmtDay(msg.ts);
    if (day !== lastDay) {
      lastDay = day;
      const sep = el('div', 'day-sep');
      sep.append(el('span', null, day));
      msgs.append(sep);
    }
    msgs.append(renderMsg(msg, conv));
  }
  if (!S.messages.length && !S.msgsLoading) {
    msgs.append(el('div', 'list-note', 'Chưa có tin nhắn nào trong hội thoại này.'));
  }
  msgs.addEventListener('scroll', () => {
    if (msgs.scrollTop < 60 && S.hasMoreOlder && !S.msgsLoading) loadOlder();
  });
  chat.append(msgs);

  chat.append(el('div', 'typing', S.typingName ? `${S.typingName} đang soạn tin…` : ''));

  const composer = el('div', 'composer');
  const ta = el('textarea');
  ta.rows = 1;
  ta.placeholder = 'Nhập tin nhắn… (Enter để gửi, Shift+Enter xuống dòng)';
  const sendBtn = el('button', 'send-btn', '➤');
  sendBtn.title = 'Gửi';
  const acc = activeAccount();
  const canSend = S.status === 'connected' && !(acc && acc.locked);
  ta.disabled = !canSend;
  sendBtn.disabled = !canSend;
  let lastTyping = 0;
  ta.addEventListener('input', () => {
    autoGrow(ta);
    const now = Date.now();
    if (now - lastTyping > 3000 && ta.value.trim()) {
      lastTyping = now;
      window.zaleha.typing(S.activeAcc, conv.id).catch(() => null);
    }
  });
  ta.addEventListener('keydown', (e) => {
    if (e.key === 'Enter' && !e.shiftKey) {
      e.preventDefault();
      doSend(ta);
    }
  });
  sendBtn.addEventListener('click', () => doSend(ta));
  composer.append(ta, sendBtn);
  chat.append(composer);
  return chat;
}

function autoGrow(ta) {
  ta.style.height = 'auto';
  ta.style.height = Math.min(130, ta.scrollHeight) + 'px';
}

async function doSend(ta) {
  const text = ta.value.trim();
  if (!text || !S.activeConv) return;
  ta.value = '';
  autoGrow(ta);
  try {
    const r = await window.zaleha.send(S.activeAcc, S.activeConv.id, text, null);
    if (r && r.message) upsertMessage(r.message, true);
    bumpConv(S.activeAcc, S.activeConv.id, text, Date.now(), false);
    render();
  } catch (e) {
    ta.value = text;
    toast(`Không gửi được: ${cleanErr(e)}`);
    render();
  }
}

// --------------------------------------------------------------- messages

function linkifyInto(node, text) {
  const re = /(https?:\/\/[^\s<>"']+)/g;
  let last = 0;
  let m;
  while ((m = re.exec(text)) !== null) {
    if (m.index > last) node.append(document.createTextNode(text.slice(last, m.index)));
    const a = el('a', null, m[1]);
    a.href = m[1];
    a.addEventListener('click', (e) => {
      e.preventDefault();
      window.zaleha.openExternal(m[1]);
    });
    node.append(a);
    last = m.index + m[1].length;
  }
  if (last < text.length) node.append(document.createTextNode(text.slice(last)));
}

function photoEl(acc, item, thumb) {
  const img = el('img', 'photo');
  img.alt = 'Ảnh';
  img.style.minWidth = '120px';
  img.style.minHeight = '90px';
  img.style.background = '#eef0f3';
  window.zaleha.media(acc, item.id, thumb)
    .then((dataUrl) => { img.src = dataUrl; img.style.minWidth = ''; img.style.minHeight = ''; })
    .catch(() => { img.replaceWith(el('div', 'media-ph', 'Không tải được ảnh')); });
  img.addEventListener('click', async () => {
    try {
      const full = await window.zaleha.media(acc, item.id, false);
      overlayEl.replaceChildren();
      const big = el('img');
      big.src = full;
      overlayEl.append(big);
      overlayEl.classList.remove('hidden');
    } catch (e) {
      toast(cleanErr(e));
    }
  });
  return img;
}

function renderMsg(msg, conv) {
  const row = el('div', 'msg-row' + (msg.mine ? ' mine' : ''));
  if (!msg.mine && conv.kind === 1) {
    row.append(avatarEl(msg.senderName, msg.sender, msg.senderAvatar, S.activeAcc));
  }
  const bubble = el('div', 'bubble' + (msg.recalled ? ' recalled' : ''));
  if (!msg.mine && conv.kind === 1 && msg.senderName) {
    bubble.append(el('div', 'sender', msg.senderName));
  }
  if (msg.recalled) {
    bubble.append(document.createTextNode('Tin nhắn đã bị thu hồi'));
  } else {
    if (msg.reply && (msg.reply.preview || msg.reply.senderName)) {
      const q = el('div', 'reply-quote');
      if (msg.reply.senderName) q.append(el('b', null, msg.reply.senderName));
      q.append(document.createTextNode(msg.reply.preview || ''));
      bubble.append(q);
    }
    const attach = msg.attach || {};
    const items = attach.items || (attach.id ? [{ id: attach.id }] : []);
    if (msg.kind === 1 && items.length) {
      const grid = el('div', items.length > 1 ? 'img-grid' : '');
      for (const item of items) grid.append(photoEl(S.activeAcc, item, true));
      bubble.append(grid);
    } else if (msg.kind === 7) {
      if (items.length) {
        const grid = el('div', '');
        for (const item of items) grid.append(photoEl(S.activeAcc, item, true));
        bubble.append(grid);
      }
      bubble.append(el('div', 'media-ph', '▶ Video — xem trên điện thoại'));
    } else if (msg.kind === 4) {
      const stickerUrl = attach.zaloSticker && attach.zaloSticker.url;
      if (stickerUrl && /^https:\/\//.test(stickerUrl)) {
        const img = el('img', 'sticker');
        img.src = stickerUrl;
        img.alt = 'Nhãn dán';
        bubble.append(img);
      } else if (msg.body) {
        const big = el('div', null, msg.body);
        big.style.fontSize = '42px';
        bubble.append(big);
      }
    } else if (msg.kind === 3) {
      const dur = attach.durationMs || attach.duration || 0;
      bubble.append(el('div', null, `🎙 Tin nhắn thoại${dur ? ` · ${Math.round(dur / 1000)} giây` : ''} — nghe trên điện thoại`));
    } else if (msg.kind === 2) {
      const size = attach.size ? ` · ${(attach.size / 1024).toFixed(0)} KB` : '';
      bubble.append(el('div', null, `📎 ${attach.name || msg.body || 'Tệp đính kèm'}${size}`));
    } else if (msg.kind === 5 && msg.poll) {
      bubble.append(el('div', null, `📊 ${msg.poll.question || 'Bình chọn'}`));
      for (const opt of msg.poll.options || []) {
        const o = el('div', 'poll-opt');
        o.append(el('span', null, opt.text), el('span', null, `${opt.votes || 0} phiếu`));
        bubble.append(o);
      }
    } else if (attach.card && attach.card.title) {
      bubble.append(el('div', null, attach.card.title));
      if (attach.card.desc) bubble.append(el('div', null, attach.card.desc));
    }
    if (msg.body && msg.kind !== 4 && !(msg.kind === 2 && !attach.name)) {
      const bodyEl = el('div');
      linkifyInto(bodyEl, msg.body);
      bubble.append(bodyEl);
    }
    const pv = attach.preview;
    if (pv && pv.url) {
      const card = el('div', 'link-card');
      if (pv.image && /^https:\/\//.test(pv.image)) {
        const img = el('img'); img.src = pv.image; img.alt = ''; card.append(img);
      }
      const lc = el('div', 'lc-body');
      if (pv.title) lc.append(el('div', 'lc-title', pv.title));
      if (pv.desc) lc.append(el('div', 'lc-desc', pv.desc));
      lc.append(el('div', 'lc-host', pv.host || pv.url));
      card.append(lc);
      card.addEventListener('click', () => window.zaleha.openExternal(pv.url));
      bubble.append(card);
    }
    if (msg.reactions && msg.reactions.length) {
      bubble.append(el('div', 'reactions',
        msg.reactions.map((r) => `${r.e}${r.n > 1 ? ' ' + r.n : ''}`).join('  ')));
    }
  }
  const meta = el('div', 'meta', fmtClock(msg.ts) + (msg.mine ? (msg.status === -1 ? ' · lỗi gửi' : ' ✓') : ''));
  bubble.append(meta);
  row.append(bubble);
  return row;
}

// ------------------------------------------------------------------- data

async function loadAll() {
  await loadAccounts();
  await loadConvs();
  render();
}

async function loadAccounts() {
  try {
    const r = await window.zaleha.accounts();
    S.accounts = r.accounts || [];
    if (!S.activeAcc || !S.accounts.some((a) => a.id === S.activeAcc)) {
      S.activeAcc = r.active || (S.accounts[0] && S.accounts[0].id) || null;
    }
  } catch (e) {
    if (e && /401|thu hồi/.test(cleanErr(e))) S.status = 'unauthorized';
  }
}

async function loadConvs() {
  if (!S.activeAcc) { S.convs = []; render(); return; }
  S.convsLoading = true;
  try {
    const r = await window.zaleha.conversations(S.activeAcc, { q: S.searchQ, offset: 0, limit: 200 });
    S.convs = r.conversations || [];
    if (S.activeConv) {
      const fresh = S.convs.find((c) => c.id === S.activeConv.id);
      if (fresh) S.activeConv = fresh;
    }
  } catch (e) {
    if (/423|khoá/.test(cleanErr(e))) S.convs = [];
  } finally {
    S.convsLoading = false;
    render();
  }
}

async function switchAccount(accId) {
  if (accId === S.activeAcc) return;
  S.activeAcc = accId;
  S.activeConv = null;
  S.messages = [];
  S.searchQ = '';
  window.zaleha.setLastAcc(accId).catch(() => null);
  render();
  await loadConvs();
}

async function openConv(conv) {
  S.activeConv = conv;
  S.messages = [];
  S.hasMoreOlder = false;
  S.msgsLoading = true;
  conv.unread = 0;
  render();
  try {
    const r = await window.zaleha.messages(S.activeAcc, conv.id, { limit: 50 });
    if (S.activeConv && S.activeConv.id === conv.id) {
      S.messages = r.messages || [];
      S.hasMoreOlder = !!r.hasMore;
    }
    window.zaleha.read(S.activeAcc, conv.id).catch(() => null);
  } catch (e) {
    toast(cleanErr(e));
  } finally {
    S.msgsLoading = false;
    render();
    const ta = $('.composer textarea');
    if (ta) ta.focus();
  }
}

async function loadOlder() {
  if (!S.activeConv || S.msgsLoading || !S.messages.length) return;
  const oldest = S.messages[0];
  const msgsEl = $('.msgs');
  const prevHeight = msgsEl ? msgsEl.scrollHeight : 0;
  S.msgsLoading = true;
  try {
    const r = await window.zaleha.messages(S.activeAcc, S.activeConv.id, {
      before: oldest.ts, beforeRow: oldest.rowid, limit: 50,
    });
    const known = new Set(S.messages.map((m) => m.id));
    const older = (r.messages || []).filter((m) => !known.has(m.id));
    S.messages = older.concat(S.messages);
    S.hasMoreOlder = !!r.hasMore;
  } catch (e) {
    toast(cleanErr(e));
  } finally {
    S.msgsLoading = false;
    render();
    const m2 = $('.msgs');
    if (m2 && prevHeight) m2.scrollTop = m2.scrollHeight - prevHeight;
  }
}

function upsertMessage(msg, scroll) {
  const i = S.messages.findIndex((m) => m.id === msg.id);
  if (i >= 0) S.messages[i] = msg;
  else S.messages.push(msg);
  S.messages.sort((a, b) => (a.ts - b.ts) || ((a.rowid || 0) - (b.rowid || 0)));
  return scroll;
}

function bumpConv(acc, convId, preview, ts, countUnread) {
  if (acc !== S.activeAcc) {
    const a = S.accounts.find((x) => x.id === acc);
    if (a && countUnread) a.unread = (a.unread || 0) + 1;
    return;
  }
  const i = S.convs.findIndex((c) => c.id === convId);
  if (i < 0) { loadConvs(); return; }
  const conv = S.convs[i];
  if (preview) conv.lastPreview = preview;
  if (ts) conv.lastTs = ts;
  const isOpen = S.activeConv && S.activeConv.id === convId;
  if (countUnread && !isOpen && !conv.muted) conv.unread = (conv.unread || 0) + 1;
  if (isOpen) conv.unread = 0;
  S.convs.splice(i, 1);
  // Keep pinned conversations first, like Zalo.
  let insertAt = 0;
  if (!conv.pinned) {
    while (insertAt < S.convs.length && S.convs[insertAt].pinned) insertAt++;
  }
  S.convs.splice(insertAt, 0, conv);
}

let refreshTimer = null;
function scheduleRefresh() {
  clearTimeout(refreshTimer);
  refreshTimer = setTimeout(async () => {
    await loadAccounts();
    await loadConvs();
  }, 400);
}

function previewOf(msg) {
  if (msg.recalled) return 'Tin nhắn đã bị thu hồi';
  if (msg.body) return (msg.mine ? 'Bạn: ' : '') + msg.body;
  return { 1: '[Ảnh]', 2: '[Tệp]', 3: '[Tin nhắn thoại]', 4: '[Nhãn dán]', 5: '[Bình chọn]', 7: '[Video]' }[msg.kind] || '[Tin nhắn]';
}

function onEvent(event) {
  if (!event || !event.type) return;
  switch (event.type) {
    case 'connected':
      S.status = 'connected';
      loadAll();
      break;
    case 'message': {
      const msg = event.msg;
      if (!msg) break;
      const isOpen = event.acc === S.activeAcc && S.activeConv && S.activeConv.id === event.conv;
      if (isOpen) {
        upsertMessage(msg, true);
        if (!msg.mine) window.zaleha.read(event.acc, event.conv).catch(() => null);
      }
      bumpConv(event.acc, event.conv, previewOf(msg), msg.ts, !msg.mine);
      render();
      break;
    }
    case 'message_updated': {
      const msg = event.msg;
      if (msg && event.acc === S.activeAcc && S.activeConv && S.activeConv.id === event.conv) {
        upsertMessage(msg, false);
        render();
      }
      break;
    }
    case 'typing':
      if (event.acc === S.activeAcc && S.activeConv && S.activeConv.id === event.conv) {
        S.typingName = event.name || 'Đối phương';
        render();
        clearTimeout(S.typingTimer);
        S.typingTimer = setTimeout(() => { S.typingName = null; render(); }, 4000);
      }
      break;
    case 'conv_changed':
    case 'unread':
    case 'accounts_changed':
    case 'account_state':
    case 'history_loaded':
      scheduleRefresh();
      break;
    default:
      break;
  }
}

overlayEl.addEventListener('click', () => overlayEl.classList.add('hidden'));
document.addEventListener('click', (e) => {
  if (S.menuOpen && !e.target.closest('.menu') && !e.target.closest('.rail-btn')) {
    S.menuOpen = false;
    render();
  }
});

(async function init() {
  try {
    const st = await window.zaleha.getState();
    S.status = st.status;
    S.paired = st.paired;
    S.host = st.host;
    S.port = st.port;
    S.deviceName = st.deviceName;
    S.version = st.version;
    if (st.lastAcc) S.activeAcc = st.lastAcc;
  } catch { /* first run */ }
  window.zaleha.onEvent(onEvent);
  window.zaleha.onStatus((s) => {
    S.status = s.status;
    if (s.status === 'connected' && S.paired) loadAll();
    else render();
  });
  render();
  if (S.paired) loadAll();
})();
