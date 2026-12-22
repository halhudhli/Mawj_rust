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
sleep 4; shot 1-early
sleep 20; shot 2-home
size=$(adb shell wm size | grep -oE '[0-9]+x[0-9]+' | tail -1); echo "$size" > shots/size.txt
W=${size%x*}; H=${size#*x}
[ "$W" -gt "$H" ] || { t=$W; W=$H; H=$t; }
adb shell input swipe $((W/2)) $((H*8/10)) $((W/2)) $((H*2/10)) 400; sleep 6; shot 3-scrolled
adb shell dumpsys gfxinfo com.mawj.rust > shots/gfx.txt
adb shell am force-stop com.mawj.rust; sleep 1
adb shell am start -W -n com.mawj.rust/android.app.NativeActivity >> shots/start.txt; sleep 3; shot 4-second-start
adb shell input keyevent BACK; sleep 2; adb shell am start -n com.mawj.rust/android.app.NativeActivity; sleep 5; shot 5-after-back
adb logcat -d -s Mawj:V AndroidRuntime:E DEBUG:F libc:F > shots/log.txt
adb shell pidof com.mawj.rust || { echo "::error::التطبيق توقّف على الجهاز الافتراضي"; cat shots/log.txt; exit 1; }
