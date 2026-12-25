#!/usr/bin/env bash
# The app for televisions on a virtual Google TV, with nothing but the keys of its remote.
set -uo pipefail
cd "$(dirname "$0")/.."
mkdir -p shots
adb shell settings put global hide_error_dialogs 1
adb install -r dist/mawj.apk || exit 1
adb logcat -c
shot() { adb exec-out screencap -p > "shots/$1.png"; }
key() { for k in "$@"; do adb shell input keyevent $k; sleep 0.7; done; }
U=19 D=20 L=21 R=22 K=23
python3 ci/sample.py & S=$!
adb shell cmd package query-activities --brief -a android.intent.action.MAIN -c android.intent.category.LEANBACK_LAUNCHER | grep mawj
adb shell am start -W -n com.mawj.rust/android.app.NativeActivity; sleep 25; shot 1-first; adb shell wm size; adb shell wm density
key 4; sleep 20; shot 2-home
key $D; shot 3-down; key $D $D $D $L; sleep 1; shot 4-poster; key $K; sleep 9; shot 5-title; key $D $D $D; shot 6-title-below; key 4; sleep 3; shot 7-back
key $R $R; shot 8-rail; key $D $D $K; sleep 3; shot 9-search; key $L $U $U; shot 10-field; key $K; sleep 3; shot 11-keyboard; adb shell input text "sea"; sleep 5; shot 12-found
key 4; sleep 1; key 4; sleep 2; shot 13-out
# The trial add-on of this machine: from the rows to the film, and out again.
adb shell am force-stop com.mawj.rust; sleep 1
echo '{"guest":true,"profile":null,"addons":["http://10.0.2.2:8099/manifest.json"],"choices":[],"progress":[]}' > /tmp/me.json
adb shell "run-as com.mawj.rust sh -c 'rm -f files/home.json; cat > files/me.json; ls files'" < /tmp/me.json
adb shell am start -W -n com.mawj.rust/android.app.NativeActivity; sleep 15; key $D; shot 20-home
key $D $D $D $L $L; sleep 1; shot 21-poster; key $K; sleep 9; shot 22-title; key $K; sleep 8; shot 23-sources; key $K; sleep 10; key $R; shot 24-film
sleep 5; key $K; sleep 1; shot 25-paused; key $D $D; shot 26-dock; key $K; sleep 2; shot 27-panel; key 4 4; sleep 2; key 4; sleep 2; key 4; sleep 3; shot 28-back
adb logcat -d -s Mawj:V AndroidRuntime:E DEBUG:F libc:F > shots/log.txt
kill $S
for f in shots/*.png; do
  convert "$f" -resize 900x -quality 70 /tmp/s.jpg && { echo "PIC $(basename "$f" .png)"; base64 -w 4000 /tmp/s.jpg | sed 's/^/B64 /'; echo "END"; }
done
tail -80 shots/log.txt
adb shell pidof com.mawj.rust || { echo "::error::التطبيق توقّف على التلفزيون الافتراضي"; exit 1; }
