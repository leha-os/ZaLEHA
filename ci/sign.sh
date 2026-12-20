#!/usr/bin/env bash
set -euo pipefail
umask 077
tools="$ANDROID_HOME/build-tools/34.0.0"
ks=$(mktemp)
trap 'rm -f "$ks"' EXIT
printf '%s' "$KEYSTORE_BASE64" | base64 --decode > "$ks"
"$tools/apksigner" sign --ks "$ks" --ks-key-alias "$KEY_ALIAS" --ks-pass env:STORE_PASSWORD --key-pass env:KEY_PASSWORD --out ZaLEHA-arm64.apk app-release-unsigned.apk
"$tools/apksigner" verify --verbose --print-certs ZaLEHA-arm64.apk > cert.txt
actual=$(awk '/Signer #1 certificate SHA-256 digest:/ {print $NF}' cert.txt)
[[ -n "$actual" && "$actual" == "${CERT_SHA256,,}" ]]
"$tools/aapt" dump badging ZaLEHA-arm64.apk > badging.txt
grep -F "package: name='com.leha.zaleha' versionCode='$VERSION_CODE' versionName='$VERSION_NAME'" badging.txt
python3 ci/version.py
sha256sum ZaLEHA-arm64.apk update.json > SHA256SUMS.txt
