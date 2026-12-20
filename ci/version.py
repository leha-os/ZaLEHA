"""Generate the Android and GitHub release identifiers from one build number."""
import os
import json
import hashlib
from pathlib import Path

n = int(os.environ.get('GITHUB_RUN_NUMBER', '1'))
assert 1 <= n <= 2099999968
code = 32 + n
name = f'2.23.{2+n}'
apk = Path('ZaLEHA-arm64.apk')
if apk.is_file():
    manifest = dict(versionCode=code, versionName=name,
                    apkUrl=f'https://github.com/leha-os/ZaLEHA/releases/download/v{name}/{apk.name}',
                    sha256=hashlib.sha256(apk.read_bytes()).hexdigest(),
                    notes='Xem thay đổi chi tiết trong GitHub Releases.')
    Path('update.json').write_text(json.dumps(manifest, ensure_ascii=False, indent=2)+'\n')
print(f'VERSION_CODE={code}')
print(f'VERSION_NAME={name}')
