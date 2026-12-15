# ZaLEHA Desktop LAN API (phone ⇄ computer)

The phone (ZaLEHA Android, `desktop/DesktopServer.kt`) holds the single Zalo
web session and serves this API on the LAN so the computer app never logs in
to Zalo itself (avoids single-web-session contention).

- Base: `http://<phone-lan-ip>:20118`
- Transport: plain HTTP/1.1, JSON UTF-8, `Connection: close` except SSE.
- LAN only: non-private/non-loopback source addresses are dropped.
- Auth: header `X-ZaLEHA-Token: <token>` (or `?token=` for SSE/media).
  Token = 32 random bytes hex, issued at pairing; phone stores SHA-256 only.
- Errors: `{"error":"..."}` with 400/401/403/404/413/423/500/502.
  423 = account is PIN-locked on the phone (no content exposed).
- No message content is logged on the phone.

## Endpoints

### `GET /api/ping` (no auth)
`{"app":"ZaLEHA","api":1,"version":"2.18.0","paired":false,"serverTime":...}`
`paired` reflects whether the supplied token (if any) is valid.

### `POST /api/pair` (no auth, needs pairing code)
Body `{"code":"123456","deviceName":"PC văn phòng"}` →
`{"token":"<64 hex>","deviceId":"<16 hex>","app":"ZaLEHA","api":1,"version":...}`
Code: 6 digits shown on the phone, 5-minute expiry, one-time use,
5 wrong tries invalidate it, ~0.8 s delay on failure. Re-pairing the same
device name replaces its old token.

### `GET /api/accounts` (auth)
`{"accounts":[{"id","name","label","avatar","state","unread","locked",
"active","broken","muted"}],"active":"<id|null>"}`
Phone number is deliberately not included. `state`: 0 offline, 1 connecting,
2 connected.

### `GET /api/conversations?acc=&q=&offset=0&limit=100` (auth)
Core `conv.list` with `filter:"messages"` (hidden conversations excluded).
`{"conversations":[{"id","kind","title","avatar","lastTs","lastPreview",
"unread","pinned","muted","folder"}],"hasMore":bool}`
`kind`: 0 = 1-1, 1 = group. `avatar` is a URL — fetch bytes via `/api/media`
with `id=<avatar url>`. 423 if the account is locked.

### `GET /api/messages?acc=&conv=&before=<ts>&beforeRow=<rowid>&limit=50` (auth)
Core `msg.page`, returned **oldest-first**. Page older by passing the oldest
message's `ts`/`rowid` as `before`/`beforeRow`.
`{"messages":[<msg>],"hasMore":bool}`

Message shape (whitelist of the core's JSON, see `core/Models.kt`):
```json
{"id","rowid","conv","sender","senderName","senderAvatar","ts","kind",
 "body","status","recalled","mine","pinned","fmt","reactions","myReaction",
 "reply":{"id","senderName","preview"},
 "attach":{"items":[{"id","w","h"}],"name","size","mime","durationMs",
           "preview":{"url","title","desc","host","image"},
           "zaloSticker":{"url","id"},"card":{"title","desc","image"}},
 "poll":{"id","question","multi","voters","options":[{"text","votes","mine"}]}}
```
`kind`: 0 text, 1 image, 2 file, 3 voice, 4 sticker, 5 poll, 6 system,
7 video. `status:-1` = send failed.

### `POST /api/send` (auth)
Body `{"acc","conv","text","replyTo"?}` → `{"message":<msg>}`.
Goes through the existing core path `msg.send_rich` (plain text, `fmt:[]`).
Text max 10,000 chars. 423 if locked, 502 with core error if send fails.

### `POST /api/read` (auth)
Body `{"acc","conv"}` → `{"ok":true}`. Core `conv.open` (marks read).

### `POST /api/typing` (auth)
Body `{"acc","conv"}` → `{"ok":true}`. Core `conv.typing`.

### `GET /api/media?acc=&id=&thumb=1` (auth)
Raw bytes via `Native.mediaBytes(acc, id, thumb)` (same path as the phone
UI's ImageCache; `id` is a media id or an avatar/sticker URL).
Content-Type sniffed from magic bytes. 404 if unavailable, 413 if > 32 MB,
423 if locked.

### `GET /api/events` (auth, SSE)
`text/event-stream`. First frame `{"type":"connected","serverTime":...}`,
then core realtime events, whitelisted:
- `{"type":"message"|"message_updated","acc","conv","msg":<msg>}`
  (locked account → downgraded to `{"type":"unread","acc"}`, no content)
- `{"type":"typing","acc","conv","name"}`
- `{"type":"conv_changed"|"unread"|"history_loaded"|"pins_changed","acc","conv"?}`
- `{"type":"accounts_changed"|"account_state"|"account_error","acc"?}`
Heartbeat comment `: ping` every 25 s. Revoking a device closes its stream;
reconnect then gets 401.

### `GET /` (no auth)
Small HTML help page (no data) for users who open the IP in a browser.

## Android integration notes (for the coordinator)

- New files: `android/app/src/main/java/com/leha/zaleha/desktop/`
  (`DesktopServer.kt`, `DesktopSyncService.kt`, `DesktopPairingScreen.kt`)
  + one Settings entry in `SettingsScreens.kt` opening the pairing screen
  as a full-screen Dialog (navigation files were out of worker A4's scope).
- `AndroidManifest.xml` must add (worker A4 was told not to edit it):
  ```xml
  <service android:name=".desktop.DesktopSyncService"
      android:exported="false" android:foregroundServiceType="dataSync" />
  <receiver android:name=".desktop.DesktopBootReceiver" android:exported="false">
      <intent-filter>
          <action android:name="android.intent.action.BOOT_COMPLETED" />
          <action android:name="android.intent.action.MY_PACKAGE_REPLACED" />
      </intent-filter>
  </receiver>
  ```
  Without these, sync still works while the app process is alive (the
  pairing screen starts the server directly), but it will not survive the
  app being swiped away/reboot, and `startForegroundService` will fail
  silently (caught). All needed permissions already exist in the manifest
  (INTERNET, FOREGROUND_SERVICE, FOREGROUND_SERVICE_DATA_SYNC,
  RECEIVE_BOOT_COMPLETED, WAKE_LOCK). No new dependencies; no QR library
  exists in the app (only core `qr.scan` decode), so pairing is code + IP.
- Server binds port **20118** (all interfaces, LAN sources only). Default
  OFF; persisted on/off + paired devices in SharedPreferences
  `desktop_sync`. After pairing it stays on until toggled off, so the
  computer auto-reconnects by default.
