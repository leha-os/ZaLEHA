'use strict';
/**
 * Build ZaLEHA-Desktop.exe (Windows x64, portable folder) from the official
 * Electron prebuilt: rename electron.exe, drop the app into resources/app,
 * set icon + version info with resedit (pure JS PE editor, no Wine needed).
 *   node tools/build-exe.js
 * Output: dist/ZaLEHA-Desktop-win32-x64/ + ZaLEHA-Desktop-win32-x64.zip
 *         and a copy of the .exe at ../../ZaLEHA-Desktop.exe
 * NOTE: the .exe needs the DLLs/resources next to it — ship the whole
 * folder (or the zip), not the .exe alone.
 */
const fs = require('fs');
const path = require('path');
const crypto = require('crypto');
const { execFileSync } = require('child_process');
const { downloadArtifact } = require('@electron/get');

const ELECTRON_VERSION = '45.7.0';
const ROOT = path.join(__dirname, '..');
const DIST = path.join(ROOT, 'dist', 'ZaLEHA-Desktop-win32-x64');
const ZIP_OUT = path.join(ROOT, 'ZaLEHA-Desktop-win32-x64.zip');
const EXE_COPY = path.join(ROOT, '..', 'ZaLEHA-Desktop.exe');

async function main() {
  const zipPath = await downloadArtifact({
    version: ELECTRON_VERSION, artifactName: 'electron', platform: 'win32', arch: 'x64',
  });
  console.log('electron zip:', zipPath);

  fs.rmSync(path.join(ROOT, 'dist'), { recursive: true, force: true });
  fs.mkdirSync(DIST, { recursive: true });
  execFileSync('unzip', ['-q', '-o', zipPath, '-d', DIST]);

  // Keep only Vietnamese + English locales.
  const locales = path.join(DIST, 'locales');
  for (const f of fs.readdirSync(locales)) {
    if (!['vi.pak', 'en-US.pak'].includes(f)) fs.unlinkSync(path.join(locales, f));
  }

  // App into resources/app, remove the default app.
  const resources = path.join(DIST, 'resources');
  fs.rmSync(path.join(resources, 'default_app.asar'), { force: true });
  const appDest = path.join(resources, 'app');
  fs.mkdirSync(appDest, { recursive: true });
  for (const f of ['package.json', 'main.js', 'preload.js', 'client.js', 'renderer.js', 'index.html', 'styles.css']) {
    fs.copyFileSync(path.join(ROOT, 'app', f), path.join(appDest, f));
  }
  fs.copyFileSync(path.join(ROOT, 'assets', 'icon.png'), path.join(appDest, 'icon.png'));
  fs.copyFileSync(path.join(ROOT, 'HUONG-DAN-EXE.md'), path.join(DIST, 'HUONG-DAN-EXE.md'));

  // Rename + brand the executable.
  const exePath = path.join(DIST, 'ZaLEHA-Desktop.exe');
  fs.renameSync(path.join(DIST, 'electron.exe'), exePath);
  brandExe(exePath);

  fs.copyFileSync(exePath, EXE_COPY);

  fs.rmSync(ZIP_OUT, { force: true });
  execFileSync('zip', ['-q', '-r', ZIP_OUT, 'ZaLEHA-Desktop-win32-x64'], { cwd: path.join(ROOT, 'dist') });

  for (const p of [exePath, ZIP_OUT]) {
    const data = fs.readFileSync(p);
    const sha = crypto.createHash('sha256').update(data).digest('hex');
    console.log(`${path.basename(p)}: ${data.length} bytes sha256=${sha}`);
  }
  const head = fs.readFileSync(exePath).subarray(0, 2).toString('latin1');
  console.log(`PE header MZ: ${head === 'MZ' ? 'YES' : 'NO (' + head + ')'}`);
  const total = dirSize(DIST);
  console.log(`portable folder total: ${total} bytes`);
}

function dirSize(dir) {
  let total = 0;
  for (const entry of fs.readdirSync(dir, { withFileTypes: true })) {
    const p = path.join(dir, entry.name);
    total += entry.isDirectory() ? dirSize(p) : fs.statSync(p).size;
  }
  return total;
}

/** Set icon + version strings via resedit; keep original if anything fails. */
function brandExe(exePath) {
  try {
    const ResEdit = require('resedit');
    const data = fs.readFileSync(exePath);
    const exe = ResEdit.NtExecutable.from(data);
    const res = ResEdit.NtExecutableResource.from(exe);
    const iconFile = ResEdit.Data.IconFile.from(
      fs.readFileSync(path.join(ROOT, 'assets', 'icon.ico'))
    );
    ResEdit.Resource.IconGroupEntry.replaceIconsForResource(
      res.entries, 1, 1033, iconFile.icons.map((i) => i.data)
    );
    const vi = ResEdit.Resource.VersionInfo.fromEntries(res.entries)[0];
    if (vi) {
      vi.setFileVersion(1, 0, 0, 0, 1033);
      vi.setProductVersion(1, 0, 0, 0, 1033);
      vi.setStringValues(
        { lang: 1033, codepage: 1200 },
        {
          CompanyName: 'Le Ha',
          FileDescription: 'ZaLEHA Desktop — nhan tin Zalo tren may tinh qua dien thoai ZaLEHA',
          FileVersion: '1.0.0',
          InternalName: 'ZaLEHA-Desktop',
          LegalCopyright: 'Copyright (c) 2026 Le Ha',
          OriginalFilename: 'ZaLEHA-Desktop.exe',
          ProductName: 'ZaLEHA Desktop',
          ProductVersion: '1.0.0',
        }
      );
      vi.outputToResourceEntries(res.entries);
    }
    res.outputResource(exe);
    const out = Buffer.from(exe.generate());
    // Sanity: re-parse the generated PE before replacing the original.
    ResEdit.NtExecutable.from(out);
    if (out.subarray(0, 2).toString('latin1') !== 'MZ') throw new Error('bad MZ');
    fs.writeFileSync(exePath, out);
    console.log('icon + version info applied (resedit)');
  } catch (e) {
    console.warn('WARNING: branding failed, keeping stock electron.exe binary:', e.message);
  }
}

main().catch((e) => {
  console.error('BUILD FAILED:', e);
  process.exit(1);
});
