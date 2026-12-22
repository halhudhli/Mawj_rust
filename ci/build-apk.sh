#!/usr/bin/env bash
# Builds the tablet APK on the GitHub machine.
set -euo pipefail
cd "$(dirname "$0")/.."
NDK=28.2.13676358
# arm64-v8a is the tablet; x86_64 is only for the trial machine on GitHub.
ABI="${MAWJ_ABI:-arm64-v8a}"
yes | "$ANDROID_HOME/cmdline-tools/latest/bin/sdkmanager" "platforms;android-36" "build-tools;36.0.0" "ndk;$NDK" >/dev/null || true
export ANDROID_NDK_HOME="$ANDROID_HOME/ndk/$NDK"
test -d "$ANDROID_NDK_HOME"
# Named outright: cargo-ndk's minimum version would otherwise be taken for the platform to compile with.
export ANDROID_JAR="$ANDROID_HOME/platforms/android-36/android.jar"
test -f "$ANDROID_JAR"
command -v cargo-ndk >/dev/null || cargo install cargo-ndk --version 4.1.2 --locked
cargo ndk -t "$ABI" --platform 26 -o android/app/build/rust build --release --locked -p mawj-app --lib

if [ -n "${MAWJ_KEYSTORE_B64:-}" ]; then
  export MAWJ_KEYSTORE_FILE="$RUNNER_TEMP/owner.keystore"
  printf '%s' "$MAWJ_KEYSTORE_B64" | base64 -d > "$MAWJ_KEYSTORE_FILE"
  echo "SIGNED=owner" >> "$GITHUB_ENV"
else
  # No key yet: a throw-away one, good for trying the app. The next build cannot update over it.
  export MAWJ_KEYSTORE_FILE="$RUNNER_TEMP/once.keystore" MAWJ_KEY_ALIAS=once
  MAWJ_KEYSTORE_PASSWORD="$(openssl rand -hex 16)"; export MAWJ_KEYSTORE_PASSWORD
  keytool -genkeypair -keystore "$MAWJ_KEYSTORE_FILE" -storepass "$MAWJ_KEYSTORE_PASSWORD" -keypass "$MAWJ_KEYSTORE_PASSWORD" \
    -alias once -keyalg RSA -keysize 3072 -validity 400 -dname "CN=Mawj trial"
  echo "SIGNED=once" >> "$GITHUB_ENV"
fi
gradle :android:app:assembleRelease --no-daemon --console=plain
mkdir -p dist
cp android/app/build/outputs/apk/release/app-release.apk dist/mawj.apk
BT="$ANDROID_HOME/build-tools/36.0.0"
"$BT/apksigner" verify dist/mawj.apk
"$BT/zipalign" -c -P 16 4 dist/mawj.apk
unzip -l dist/mawj.apk | grep libmawj.so
"$ANDROID_NDK_HOME"/toolchains/llvm/prebuilt/linux-x86_64/bin/llvm-nm -D --defined-only android/app/build/rust/$ABI/libmawj.so | grep -E 'ANativeActivity_onCreate'
ls -lh dist/mawj.apk
