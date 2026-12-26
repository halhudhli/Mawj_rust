#!/usr/bin/env bash
# Builds the tablet APK on the GitHub machine.
set -euo pipefail
cd "$(dirname "$0")/.."
# The drawing library is prebuilt with this generation of tools; an older one lacks part of its C++ runtime.
NDK=29.0.14206865
# arm64-v8a is the tablet; x86_64 is only for the trial machine on GitHub.
ABI="${MAWJ_ABI:-arm64-v8a}"
yes | "$ANDROID_HOME/cmdline-tools/latest/bin/sdkmanager" "platforms;android-36" "build-tools;36.0.0" "ndk;$NDK" >/dev/null || true
export ANDROID_NDK_HOME="$ANDROID_HOME/ndk/$NDK" ANDROID_NDK="$ANDROID_HOME/ndk/$NDK" ANDROID_NDK_ROOT="$ANDROID_HOME/ndk/$NDK"
test -d "$ANDROID_NDK_HOME"
# Named outright: cargo-ndk's minimum version would otherwise be taken for the platform to compile with.
export ANDROID_JAR="$ANDROID_HOME/platforms/android-36/android.jar"
test -f "$ANDROID_JAR"
command -v cargo-ndk >/dev/null || cargo install cargo-ndk --version 4.1.2 --locked
# The locked fonts, when the owner's key is at hand.
if [ -n "${MAWJ_SIGNING:-}" ]; then
  export MAWJ_SEALED="$RUNNER_TEMP/faces"
  bash ci/seal.sh open crates/app/faces/sealed.bin "$MAWJ_SEALED" || { echo "::error::تعذّر فتح الخطوط المقفلة بالسر MAWJ_SIGNING"; exit 1; }
fi
cargo ndk -t "$ABI" --platform 26 -o android/app/build/rust build --release --locked -p mawj-app --lib

# The owner's key is one secret, «password:keystore in base64». Stray spaces from pasting do no harm.
SIGNING="$(printf '%s' "${MAWJ_SIGNING:-}" | tr -d '[:space:]')"
if [ -n "$SIGNING" ]; then
  export MAWJ_KEYSTORE_FILE="$RUNNER_TEMP/owner.keystore" MAWJ_KEY_ALIAS=mawj MAWJ_KEYSTORE_PASSWORD="${SIGNING%%:*}"
  echo "::add-mask::$MAWJ_KEYSTORE_PASSWORD"
  printf '%s' "${SIGNING#*:}" | base64 -d > "$MAWJ_KEYSTORE_FILE" || true
  keytool -list -keystore "$MAWJ_KEYSTORE_FILE" -storepass "$MAWJ_KEYSTORE_PASSWORD" -alias mawj >/dev/null 2>&1 \
    || { echo "::error::قيمة السر MAWJ_SIGNING ناقصة أو فيها خطأ"; exit 1; }
  echo "signed=owner" >> "$GITHUB_OUTPUT"
else
  # No key yet: a throw-away one, good for trying the app. The next build cannot update over it.
  export MAWJ_KEYSTORE_FILE="$RUNNER_TEMP/once.keystore" MAWJ_KEY_ALIAS=once
  MAWJ_KEYSTORE_PASSWORD="$(openssl rand -hex 16)"; export MAWJ_KEYSTORE_PASSWORD
  keytool -genkeypair -keystore "$MAWJ_KEYSTORE_FILE" -storepass "$MAWJ_KEYSTORE_PASSWORD" -keypass "$MAWJ_KEYSTORE_PASSWORD" \
    -alias once -keyalg RSA -keysize 3072 -validity 400 -dname "CN=Mawj trial"
  echo "signed=once" >> "$GITHUB_OUTPUT"
fi
# The virtual tablet has no film decoder of its own: it is given pictures it can keep up with.
if [ "$ABI" = x86_64 ]; then
  for f in android/app/src/main/assets/openers/small/*.mp4; do
    ffmpeg -v error -y -i "$f" -vf "scale=512:402,fps=30" -c:v libx264 -preset fast -crf 24 -pix_fmt yuv420p -c:a copy /tmp/one.mp4 && mv /tmp/one.mp4 "$f"
  done
fi
# The public library store sometimes answers «too many requests»; waiting is enough.
for turn in 1 2 3 4; do
  gradle :android:app:assembleRelease --no-daemon --console=plain && break
  [ $turn = 4 ] && exit 1
  sleep $((turn * 45))
done
mkdir -p dist
cp android/app/build/outputs/apk/release/app-release.apk dist/mawj.apk
BT="$ANDROID_HOME/build-tools/36.0.0"
"$BT/apksigner" verify --print-certs dist/mawj.apk | grep -i "SHA-256 digest"
"$BT/zipalign" -c -P 16 4 dist/mawj.apk
unzip -l dist/mawj.apk | grep '\.so'
for l in libmawj libmpv libavcodec; do unzip -l dist/mawj.apk | grep -q "lib/$ABI/$l.so" || { echo "::error::$l ناقصة"; exit 1; }; done
NM="$ANDROID_NDK_HOME/toolchains/llvm/prebuilt/linux-x86_64/bin/llvm-nm"
"$NM" -D --defined-only "android/app/build/rust/$ABI/libmawj.so" | grep ANativeActivity_onCreate
# Every name it asks for has to be in the system of Android 8, or in the libraries beside it.
SYS="$ANDROID_NDK_HOME/toolchains/llvm/prebuilt/linux-x86_64/sysroot/usr/lib/$(case $ABI in arm64-v8a) echo aarch64-linux-android;; armeabi-v7a) echo arm-linux-androideabi;; x86) echo i686-linux-android;; *) echo x86_64-linux-android;; esac)/26"
rm -rf /tmp/own; mkdir -p /tmp/own; unzip -q -o dist/mawj.apk "lib/$ABI/*" -d /tmp/own
for f in "$SYS"/*.so /tmp/own/lib/"$ABI"/*.so; do "$NM" -D --defined-only "$f" 2>/dev/null || true; done | awk '{print $NF}' | sed 's/@.*//' | sort -u > /tmp/known
"$NM" -D --undefined-only "android/app/build/rust/$ABI/libmawj.so" | grep ' U ' | awk '{print $NF}' | sed 's/@.*//' | sort -u | comm -23 - /tmp/known > /tmp/lost
if [ -s /tmp/lost ]; then head -20 /tmp/lost; echo "::error::أسماء ناقصة في مكتبة $ABI"; exit 1; fi
# A C++ name left open here means the app would close the moment it is opened.
if "$NM" -D --undefined-only "android/app/build/rust/$ABI/libmawj.so" | grep __ndk1; then
  echo "::error::مكتبة C++ ناقصة داخل التطبيق"; exit 1
fi
ls -lh dist/mawj.apk
