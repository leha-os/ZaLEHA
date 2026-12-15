# ZaLEHA Desktop (Windows .exe) — by Le Ha

Companion app for ZaLEHA on the phone: Zalo-PC-like chat on Windows,
realtime-synced with the phone over LAN. The phone holds the Zalo session
and serves a small HTTP/JSON + SSE API (see `API.md`); the computer never
logs in to Zalo itself, so there is no single-web-session contention.

User guide (Vietnamese): `HUONG-DAN-EXE.md`.

## Layout

- `app/` — Electron app source shipped inside the .exe (`resources/app`):
  - `main.js` — window, config persistence (`userData/zaleha-desktop.json`),
    auto-reconnect to the last paired phone, IPC, media cache.
  - `client.js` — phone API client (also used unchanged by the tests).
  - `preload.js` — contextBridge (`window.zaleha`), sandboxed renderer.
  - `renderer.js`/`index.html`/`styles.css` — pairing screen, account
    rail, conversation list + search, chat history, composer, realtime SSE.
- `assets/` — app icon (`icon.png`, `icon.ico`).
- `test/mock-server.js` — mock of the phone server (same API), pair code
  `123456`, for development/tests. Not shipped in the .exe.
- `test/protocol.test.js` — real client vs mock (29 checks).
- `test/renderer.test.js` — real renderer in jsdom over real client + mock
  (13 checks, incl. XSS escaping).
- `tools/build-exe.js` — builds the portable Windows folder + zip from the
  official Electron 45.7.0 win32-x64 prebuilt (renamed `electron.exe`,
  icon/version via resedit, locales pruned to vi + en-US).
- `dist/ZaLEHA-Desktop-win32-x64/` — built portable folder (ship whole
  folder; the .exe needs its DLLs/`resources` beside it).
- `ZaLEHA-Desktop-win32-x64.zip` — zipped portable folder for delivery.

Phone side lives in the Android source:
`src/android/app/src/main/java/com/leha/zaleha/desktop/`
(`DesktopServer.kt`, `DesktopSyncService.kt`, `DesktopPairingScreen.kt`)
plus one Settings entry. Manifest entries the coordinator must add are in
`API.md` and in `DesktopSyncService.kt`'s header comment.

## Build & test

```sh
npm install
npm test            # protocol + renderer headless tests
npm run build:exe   # downloads Electron win32-x64, assembles dist/ + zip
npm run mock        # mock phone server on :20118 (pair code 123456)
```

## Status/honesty box

- Built and verified on Linux: PE32+ x86-64 GUI executable, MZ header,
  icon + version resources, protocol + renderer tests green.
- **Not yet run on a real Windows machine, and the Android side has not
  been compiled in this environment (no JDK)** — the coordinator's 2.18.0
  build + Ha's real-device/Windows test are still required.
- The .exe is unsigned: Windows SmartScreen will warn on first run
  (More info → Run anyway), documented in the user guide.
