const { downloadArtifact } = require('@electron/get');
(async () => {
  const p = await downloadArtifact({ version: '45.7.0', artifactName: 'electron', platform: 'win32', arch: 'x64' });
  console.log('ZIP:', p);
})().catch(e => { console.error('ERR', e.message); process.exit(1); });
