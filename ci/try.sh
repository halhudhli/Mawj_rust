#!/usr/bin/env bash
# Opens the app on a virtual tablet, walks through it and keeps what the screen showed.
set -uo pipefail
cd "$(dirname "$0")/.."
mkdir -p shots
adb shell settings put secure immersive_mode_confirmations confirmed
adb install -r dist/mawj.apk
adb logcat -c
adb shell am start -W -n com.mawj.rust/android.app.NativeActivity | tee shots/start.txt
shot() { adb exec-out screencap -p > "shots/$1.png"; }
sleep 45; shot 1-sign-in
adb shell input keyevent BACK
sleep 25; shot 2-home
size=$(adb shell wm size | grep -oE '[0-9]+x[0-9]+' | tail -1); echo "$size" > shots/size.txt
W=${size%x*}; H=${size#*x}
[ "$W" -gt "$H" ] || { t=$W; W=$H; H=$t; }
adb shell input swipe $((W/2)) $((H*8/10)) $((W/2)) $((H*2/10)) 400; sleep 8; shot 3-scrolled
adb shell input tap $((W*68/100)) $((H*45/100)); sleep 10; shot 6-title
adb shell input swipe $((W/2)) $((H*8/10)) $((W/2)) $((H*2/10)) 400; sleep 6; shot 7-title-below
adb shell input keyevent BACK; sleep 2
adb shell dumpsys gfxinfo com.mawj.rust > shots/gfx.txt
adb shell am force-stop com.mawj.rust; sleep 1
adb shell am start -W -n com.mawj.rust/android.app.NativeActivity >> shots/start.txt; sleep 3; shot 4-second-start
adb shell input keyevent BACK; sleep 2; adb shell am start -n com.mawj.rust/android.app.NativeActivity; sleep 5; shot 5-after-back
adb logcat -d -s Mawj:V AndroidRuntime:E DEBUG:F libc:F > shots/log.txt
# Small copies go to the log, so the pictures can be seen without downloading anything.
for f in shots/*.png; do
  convert "$f" -resize 900x -quality 70 /tmp/s.jpg && { echo "PIC $(basename "$f" .png)"; base64 -w 4000 /tmp/s.jpg | sed 's/^/B64 /'; echo "END"; }
done
head -40 shots/gfx.txt; cat shots/log.txt | tail -40
adb shell pidof com.mawj.rust || { echo "::error::التطبيق توقّف على الجهاز الافتراضي"; exit 1; }
