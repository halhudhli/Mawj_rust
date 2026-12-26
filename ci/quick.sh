#!/usr/bin/env bash
# Opens the app on a virtual tablet, walks through it and keeps what the screen showed.
set -uo pipefail
cd "$(dirname "$0")/.."
mkdir -p shots
adb shell settings put secure immersive_mode_confirmations confirmed
adb install -r dist/mawj.apk
adb logcat -c
# The emulator's own launcher stops answering at times, and its message would cover the app.
adb shell settings put global hide_error_dialogs 1
adb shell am start -W -n com.mawj.rust/android.app.NativeActivity | tee shots/start.txt
shot() { adb exec-out screencap -p > "shots/$1.png"; }
sleep 15; adb shell input keyevent BACK; sleep 3
size=$(adb shell wm size | grep -oE '[0-9]+x[0-9]+' | tail -1); W=${size%x*}; H=${size#*x}
[ "$W" -gt "$H" ] || { t=$W; W=$H; H=$t; }
slide() { adb shell input swipe $((W/2)) $((H*$1/1000)) $((W/2)) $((H*$2/1000)) 1500; sleep 2; }
up() { :; }
# A film from the add-on that runs on this machine, from its page to the player.
python3 ci/sample.py & S=$!
adb shell am force-stop com.mawj.rust
adb root; sleep 4; adb wait-for-device
D=/data/data/com.mawj.rust/files
echo '{"guest":true,"profile":null,"addons":["http://10.0.2.2:8099/manifest.json"],"choices":[],"progress":[]}' > /tmp/me.json
adb push /tmp/me.json $D/me.json
# The app's own rows would push the sample's films out of reach of the first part of this walk.
echo '{"isles":false,"top_ten":false,"because":false,"next_row":false,"match_rate":false,"smooth_motion":false}' > /tmp/settings.json; adb push /tmp/settings.json $D/settings.json; adb shell "chown \$(stat -c %u:%g $D) $D/settings.json; restorecon $D/settings.json"
adb shell "rm -f $D/home.json; chown \$(stat -c %u:%g $D) $D/me.json; restorecon $D/me.json"
# Some makers write the system's list of fonts in their own way; here it is taken away altogether.
echo '<x/>' > /tmp/fonts.xml; adb push /tmp/fonts.xml /data/local/tmp/fonts.xml; adb shell "chcon u:object_r:system_file:s0 /data/local/tmp/fonts.xml; mount -o bind /data/local/tmp/fonts.xml /system/etc/fonts.xml; cat /system/etc/fonts.xml"
adb shell am start -W -n com.mawj.rust/android.app.NativeActivity; sleep 12; shot 8-sample-home
find_word() { adb shell uiautomator dump /sdcard/w.xml >/dev/null 2>&1; adb shell cat /sdcard/w.xml | tr '>' '\n' | grep -m1 "text=\"$1" | grep -oE 'bounds="[^"]*"' | grep -oE '[0-9]+' | tr '\n' ' '; }
# The first films stand below the edge: the page goes to its top, then up by the height of tonight's card.
lift() { for i in 1 2; do adb shell input swipe $((W/2)) $((H*300/1000)) $((W/2)) $((H*800/1000)) 200; sleep 1; done; adb shell input swipe $((W/2)) $((H*440/1000)) $((W/2)) $((H*305/1000)) 1500; sleep 1; }
first() { lift; tap 827 885; }
second() { lift; tap 667 885; }
tap() { adb shell input tap $((W*$1/1000)) $((H*$2/1000)); }
B() { adb shell input keyevent BACK; sleep 2; }
# «حسابي والعائلة» and the small touches, from works that are real.
own() { adb push "$1" $D/me.json; adb shell "chown \$(stat -c %u:%g $D) $D/me.json; restorecon $D/me.json"; }
adb shell am force-stop com.mawj.rust; adb shell pm grant com.mawj.rust android.permission.POST_NOTIFICATIONS; adb logcat -c
python3 - <<'P'
import json,time
now=int(time.time()*1000);day=86400000
W=["tt0111161","tt1375666","tt0903747:1:1","tt0816692","tt0245429","tt0944947:1:2","tt0468569","tt0110357","tt0133093","tt4574334:1:3","tt0109830","tt2380307","tt0088763","tt1853728"]
P=[]
for i,w in enumerate(W):
    p=w.split(":");s=len(p)==3
    P.append({"content_id":p[0],"content_type":"series" if s else "movie","video_id":w,"season":int(p[1]) if s else None,"episode":int(p[2]) if s else None,"position":1200000 if i in(1,2) else 5900000,"duration":2700000 if i==2 else 6000000,"last_watched":now-(365*day if i==4 else i*4*day)})
json.dump({"guest":True,"profile":None,"addons":["https://v3-cinemeta.strem.io/manifest.json"],"choices":[],"progress":P,"library":[{"title":{"id":"sample1","kind":"movie","name":"Trial 1"},"added_at":1,"local":True,"removed":False}]},open("/tmp/me-fam.json","w"))
P
# The scenes the app opens with, posters in turn, and «المشهد» on the tablet's own home screen.
set_to() { echo "$1" > /tmp/settings.json; adb push /tmp/settings.json $D/settings.json >/dev/null; adb shell "chown \$(stat -c %u:%g $D) $D/settings.json; restorecon $D/settings.json"; }
film() { adb shell screenrecord --bit-rate 9000000 --time-limit $2 /sdcard/r.mp4 >/dev/null 2>&1; adb pull /sdcard/r.mp4 /tmp/r-$1.mp4 >/dev/null; }
sheet() { rm -f /tmp/fr-*.jpg; ffmpeg -v error -y -i /tmp/r-$1.mp4 -vf "$2,scale=640:-2" -vsync vfr /tmp/fr-%02d.jpg; montage $(ls /tmp/fr-*.jpg | head -16) -tile 4x -geometry +3+3 shots/$1.png; }
rm -f /tmp/p; own /tmp/me-fam.json; adb shell "printf 0.22 > $D/version"
# This machine paints without a painter of its own, so it is given a small screen for what moves.
WW=$W; HH=$H; adb shell am force-stop com.mawj.rust; adb shell pm disable-user --user 0 com.google.android.apps.nexuslauncher; adb shell wm size 960x600; adb shell wm density 120; W=960; H=600; sleep 3
set_to '{"opener":0,"poster_turn":true}'; adb shell am start -W -n com.mawj.rust/android.app.NativeActivity; sleep 25; shot 130-home; slide 800 250; slide 800 250; slide 800 400; sleep 3; shot 131-row
film 131-turns 14; sheet 131-turns "fps=1.2"; adb shell input swipe $((W/2)) $((H*800/1000)) $((W/2)) $((H*350/1000)) 1500; sleep 4; film 132-turns 8; sheet 132-turns "fps=2"
adb shell wm size 640x400; adb shell wm density 80; sleep 3
k=2; for n in drop water light stars wave hall; do
  adb shell am force-stop com.mawj.rust; set_to "{\"opener\":$k}"; k=$((k+1)); sleep 1
  (adb shell screenrecord --bit-rate 9000000 --time-limit 9 /sdcard/r.mp4 >/dev/null 2>&1) & sleep 1; adb shell am start -n com.mawj.rust/android.app.NativeActivity >/dev/null; wait $!; adb pull /sdcard/r.mp4 /tmp/r-14-$n.mp4 >/dev/null; cp /tmp/r-14-$n.mp4 /tmp/r-14$n.mp4
  sheet 14$n "fps=2.5"; adb logcat -d -s Mawj:V | grep "opener $n"
done
adb shell am force-stop com.mawj.rust; adb shell wm size reset; adb shell wm density reset; adb shell pm enable com.google.android.apps.nexuslauncher; W=$WW; H=$HH; sleep 3; set_to '{"opener":0,"poster_turn":true}'; adb shell am start -W -n com.mawj.rust/android.app.NativeActivity; sleep 14
adb shell cat $D/scene.json; echo; adb shell ls -l $D/scene.img $D/scene.json
adb shell input keyevent HOME; sleep 4; shot 150-launcher; adb shell input swipe $((W*40/100)) $((H*40/100)) $((W*40/100)) $((H*40/100)) 1600; sleep 3; shot 151-held
word() { set -- $(find_word "$1"); [ -n "${3:-}" ] && echo "$(((($1+$3)/2))) $((($2+$4)/2))"; }
P=$(word Widgets); echo "widgets at $P"; [ -n "$P" ] && adb shell input tap $P; sleep 5; shot 152-widgets
P=$(word موج); echo "ours at $P"; for i in 1 2 3 4 5; do [ -n "$P" ] && break; adb shell input swipe $((W/3)) $((H*75/100)) $((W/3)) $((H*30/100)) 500; sleep 2; P=$(word موج); done; echo "ours at $P"
[ -n "$P" ] && adb shell input tap $P; sleep 4; shot 153-ours; adb shell uiautomator dump /sdcard/w.xml >/dev/null 2>&1; adb shell cat /sdcard/w.xml | tr '>' '\n' | grep -iE "text=\"(المشهد|موج|Add)|scene" | cut -c1-400
P=$(word المشهد); echo "scene at $P"; if [ -n "$P" ]; then set -- $P; adb shell input draganddrop $1 $(($2-120)) $((W*45/100)) $((H*35/100)) 2500; fi; sleep 5; shot 154-placed
adb shell dumpsys appwidget | grep -A6 "com.mawj.rust" | head -20
adb shell input tap $((W*85/100)) $((H*50/100)); sleep 2; shot 154b-at-rest; adb shell input tap $((W*45/100)) $((H*27/100)); sleep 14; shot 155-jumped
kill $S
adb logcat -d -s Mawj:V AndroidRuntime:E DEBUG:F libc:F > shots/log.txt
# Small copies go to the log, so the pictures can be seen without downloading anything.
for f in shots/*.png; do
  convert "$f" -resize 900x -quality 70 /tmp/s.jpg && { echo "PIC $(basename "$f" .png)"; base64 -w 4000 /tmp/s.jpg | sed 's/^/B64 /'; echo "END"; }
done
cat shots/log.txt | tail -140
adb shell pidof com.mawj.rust || { echo "::error::التطبيق توقّف على الجهاز الافتراضي"; exit 1; }

