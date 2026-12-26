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
adb shell pidof com.mawj.rust > shots/alive.txt

# A film from the add-on that runs on this machine, from its page to the player.
python3 ci/sample.py & S=$!
adb shell am force-stop com.mawj.rust
adb root; sleep 4; adb wait-for-device
D=/data/data/com.mawj.rust/files
echo '{"guest":true,"profile":null,"addons":["http://10.0.2.2:8099/manifest.json"],"choices":[],"progress":[]}' > /tmp/me.json
adb push /tmp/me.json $D/me.json
# The app's own rows would push the sample's films out of reach of the first part of this walk.
echo '{"isles":false,"top_ten":false,"because":false,"next_row":false,"opener":0,"poster_turn":false}' > /tmp/settings.json; adb push /tmp/settings.json $D/settings.json; adb shell "chown \$(stat -c %u:%g $D) $D/settings.json; restorecon $D/settings.json"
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
second; sleep 1; shot 8b-foreign; sleep 12; shot 8c-translated
adb shell cat $D/words.json; echo; adb shell input keyevent BACK; sleep 2
first; sleep 6; shot 9-sample-title
# Someone in the cast: the life and the works come from open sources, over the real network.
up() { adb shell input swipe $((W/2)) $((H*800/1000)) $((W/2)) $((H*${1:-250}/1000)) 700; sleep 3; }
# The ratings stand between the wave and the faces, so the page goes up a little first.
slide() { adb shell input swipe $((W/2)) $((H*$1/1000)) $((W/2)) $((H*$2/1000)) 1500; sleep 2; }
slide 800 300; shot 9a-faces; tap 820 795; sleep 7; shot 9b-person; sleep 15; shot 9c-person-rated;
# What can be done with someone: following, a birthday, a marathon, another beside them, the way between two, a scene, the lands.
B() { adb shell input keyevent BACK; sleep 2; }
adb shell pm grant com.mawj.rust android.permission.POST_NOTIFICATIONS
tap 898 790; sleep 5; tap 795 790; sleep 3; shot 9k1-follow
tap 698 790; sleep 4; shot 9k2-marathon; B
tap 612 790; sleep 3; tap 500 236; sleep 2; adb shell input text "meg%sryan"; sleep 5; tap 600 339; sleep 9; shot 9k3-sides; B; B
tap 515 790; sleep 3; tap 500 236; sleep 1; adb shell input text "cillian"; sleep 5; tap 600 339; sleep 14; shot 9k4-way; B; B
tap 380 790; sleep 5; tap 500 850; sleep 2; shot 9k5-guess; B
tap 251 790; sleep 6; shot 9k6-lands; B
up; shot 9d; up; shot 9e; up; shot 9f; up; shot 9g; up; shot 9h
tap 78 850; sleep 4; shot 9i-person-mate; adb shell input keyevent BACK; sleep 2
adb shell input keyevent BACK; sleep 3; shot 9j-title-again; up; shot 9j2-about; slide 300 900; slide 300 900; sleep 1; shot 9j3-top
tap 887 508; sleep 6; shot 10-sources
tap 111 384; sleep 20; shot 11-film
tap 500 125; sleep 1; shot 12-controls
tap 300 866; sleep 8; shot 12b-moved
adb shell input keyevent HOME; sleep 4
adb shell am start -n com.mawj.rust/android.app.NativeActivity; sleep 5; shot 13-back-to-film
tap 500 480; sleep 10; shot 14-still-playing
tap 500 125; sleep 2; tap 968 925; sleep 2; shot 15-subtitles
adb shell input keyevent BACK; sleep 1
tap 80 51; sleep 5; shot 18-floating; sleep 4; shot 19-floating-later; adb shell dumpsys activity activities | grep -o 'mWindowingMode=[a-z]*\|windowingMode=[0-9]' | sort | uniq -c | head -5
adb shell am start -n com.mawj.rust/android.app.NativeActivity; sleep 4; shot 20-back-from-floating
sleep 4; adb shell cmd media_session volume --stream 3 --get | tail -1
adb shell input swipe $((W*850/1000)) $((H*700/1000)) $((W*850/1000)) $((H*450/1000)) 400; sleep 1
adb shell input swipe $((W*150/1000)) $((H*700/1000)) $((W*150/1000)) $((H*300/1000)) 400; sleep 1
adb shell cmd media_session volume --stream 3 --get | tail -1
adb shell dumpsys window | grep -o "sbrt=[0-9.]*" | sort -u | head -3
tap 400 125; sleep 1; shot 16-controls; tap 625 925; sleep 2; shot 17-tools
tap 313 736; sleep 5; adb shell ls -l /sdcard/Android/media/com.mawj.rust
tap 400 125; sleep 1; tap 625 925; sleep 2; tap 565 569; sleep 3; shot 17b-sound
P=$(adb shell pidof com.mawj.rust | tr -d '\r'); echo "open files: $(adb shell ls /proc/$P/fd | wc -l)"
adb shell input keyevent BACK; sleep 1; adb shell input keyevent BACK; sleep 2; shot 21-left
tap 77 654; sleep 2; shot 22-download-asked
adb shell input keyevent BACK; sleep 1; adb shell input keyevent BACK; sleep 1
tap 972 494; sleep 2; tap 500 202; sleep 2; adb shell input text trial; sleep 5; shot 23-search
adb shell input keyevent BACK; sleep 2; shot 24-search-closed-keyboard
tap 972 268; sleep 3; tap 62 359; sleep 3; shot 24b-expanded
adb shell input keyevent BACK; sleep 1; shot 24c-closed-again
tap 972 572; sleep 2; tap 798 198; sleep 2; shot 25-downloads; sleep 25; shot 26-downloads-later
adb shell ls -l /sdcard/Android/data/com.mawj.rust/files
adb shell svc wifi disable; adb shell svc data disable
tap 600 300; sleep 10; shot 27-offline-film
adb shell svc wifi enable; adb shell svc data enable
adb shell top -b -n 1 | head -12
# The owner's own key: a made-up one is copied from the search page, pasted, and Google itself refuses it.
adb shell am force-stop com.mawj.rust; sleep 1; adb shell am start -W -n com.mawj.rust/android.app.NativeActivity; sleep 8
tap 972 649; sleep 2; tap 781 824; sleep 1; tap 86 271; sleep 2; tap 726 605; sleep 2; shot 34-key-nothing-to-paste
adb shell input keyevent BACK; sleep 1; tap 972 494; sleep 2; tap 500 202; sleep 2; adb shell input text not-a-real-key-not-a-real-key-1234; sleep 1
adb shell input keycombination 113 29; sleep 1; adb shell input keycombination 113 31; sleep 1; adb shell input keyevent BACK; sleep 1
tap 972 649; sleep 2; tap 781 824; sleep 1; tap 86 271; sleep 2; tap 726 605; sleep 2; shot 35-key-pasted; tap 821 605; sleep 8; shot 36-key-refused
tap 612 605; sleep 6; shot 37-browser; adb shell dumpsys activity activities | grep -m1 -i "ResumedActivity"
# The companion: without a key, then with a made-up one that Google itself refuses; for tonight, from the search page, over a title and over a film.
adb shell am force-stop com.mawj.rust; sleep 1; adb shell am start -W -n com.mawj.rust/android.app.NativeActivity; sleep 8
adb push shots/11-film.png /sdcard/Download/trial-scene.png; adb shell content call --uri content://media/ --method scan_volume --arg external_primary >/dev/null 2>&1
tap 500 768; sleep 3; shot 60-tonight; tap 500 578; sleep 5; shot 60b-tonight-no-key; adb shell input keyevent BACK; sleep 2
adb shell am force-stop com.mawj.rust; echo -n not-a-real-key-not-a-real-key-1234 > /tmp/words.key; adb push /tmp/words.key $D/words.key
adb shell "chown \$(stat -c %u:%g $D) $D/words.key; restorecon $D/words.key"
adb shell am start -W -n com.mawj.rust/android.app.NativeActivity; sleep 8
tap 972 494; sleep 3; shot 61-search
tap 836 290; sleep 4; shot 62-by-words-keyboard; adb shell input text hello; sleep 1; adb shell input keyevent ENTER; sleep 8; shot 63-by-words-refused; adb shell input keyevent BACK; sleep 2
tap 586 290; sleep 6; shot 64-picture-window; adb shell dumpsys activity activities | grep -m1 -i "ResumedActivity"
B=($(find_word trial-scene)); echo "picture at ${B[*]:-nowhere}"
[ ${#B[@]} = 4 ] && adb shell input tap $(((B[0]+B[2])/2)) $(((B[1]+B[3])/2)); sleep 9; shot 64b-picture-asked; adb shell input keyevent BACK; sleep 2
tap 712 290; sleep 6; shot 65-voice; adb shell dumpsys activity activities | grep -m1 -i "ResumedActivity"
adb shell am start -n com.mawj.rust/android.app.NativeActivity; sleep 3; shot 65b-after-voice
tap 972 185; sleep 3; tap 500 768; sleep 3; tap 640 397; sleep 1; tap 500 578; sleep 8; shot 60c-tonight-refused; adb shell input keyevent BACK; sleep 2
lift; adb shell input swipe $((W*827/1000)) $((H*885/1000)) $((W*827/1000)) $((H*885/1000)) 1200; sleep 3; shot 60d-poster-held; adb shell input keyevent BACK; sleep 2; shot 60e-home-again
first; sleep 6; tap 78 850; sleep 4; shot 66-mate-title
tap 700 870; sleep 3; adb shell input text hello; sleep 2; shot 66b-mate-keyboard; adb shell input keyevent ENTER; sleep 8; shot 66c-mate-answer
adb shell input keyevent BACK; sleep 2; tap 676 508; sleep 4; adb shell input text the; adb shell input keyevent ENTER; sleep 9; shot 66d-comparison-found; tap 780 430; sleep 7; shot 66e-comparison
adb shell input keyevent BACK; sleep 2; shot 67-title-again
tap 887 508; sleep 6; tap 111 384; sleep 20; tap 500 125; sleep 1; tap 625 925; sleep 2; shot 68-tools; tap 313 401; sleep 3; shot 69-mate-film
tap 900 860; sleep 8; shot 70-mate-film-answer
adb shell input keyevent BACK; sleep 5; shot 71-film-goes-on
adb shell input keyevent BACK; sleep 2; adb shell input keyevent BACK; sleep 1; adb shell input keyevent BACK; sleep 1
# Left by the back key and opened again: the same process, another window of the system's.
adb shell input keyevent BACK; sleep 3; adb shell am start -W -n com.mawj.rust/android.app.NativeActivity; sleep 8
first; sleep 6; tap 887 508; sleep 6; tap 111 384; sleep 20; shot 72-film-after-reopening
adb shell input keyevent BACK; sleep 2; adb shell input keyevent BACK; sleep 1; adb shell input keyevent BACK; sleep 1
# A series taken up again after five days: what happened before is offered.
adb shell am force-stop com.mawj.rust; adb shell cat $D/me.json > /tmp/me-before.json; T=$(( $(date +%s) * 1000 - 5 * 86400000 - 3600000 ))
echo '{"guest":true,"profile":null,"addons":["http://10.0.2.2:8099/manifest.json"],"choices":[],"progress":[{"content_id":"series3","content_type":"series","video_id":"series3:1:3","season":1,"episode":3,"position":60000,"duration":420000,"last_watched":'$T'}]}' > /tmp/me-away.json
own() { adb push $1 $D/me.json; adb shell "chown \$(stat -c %u:%g $D) $D/me.json; restorecon $D/me.json"; }
own /tmp/me-away.json; adb shell am start -W -n com.mawj.rust/android.app.NativeActivity; sleep 9
first; sleep 6; shot 78-series; tap 78 850; sleep 3; tap 531 778; sleep 7; shot 78b-characters; adb shell input keyevent BACK; sleep 2
tap 887 508; sleep 6; tap 111 384; sleep 7; shot 79-away; tap 850 300; sleep 7; shot 79b-before; adb shell input keyevent BACK; sleep 3; shot 79c-goes-on
adb shell am force-stop com.mawj.rust; own /tmp/me-before.json
# The rest of the player: pausing leaves the picture, the strip of pictures, two fingers, a subtitle from a file, televisions.
printf '1\n00:00:01,000 --> 00:06:50,000\nترجمة من ملف على الجهاز.\n' > /tmp/trial-words.srt; adb push /tmp/trial-words.srt /sdcard/Download/trial-words.srt; adb shell content call --uri content://media/ --method scan_volume --arg external_primary >/dev/null 2>&1
adb shell am force-stop com.mawj.rust; sleep 1; adb shell am start -W -n com.mawj.rust/android.app.NativeActivity; sleep 8
first; sleep 6; tap 887 508; sleep 6; tap 111 384; sleep 20
for k in 1 2 3; do tap 500 125; sleep 1; tap 500 480; sleep 3; shot 73-paused-$k; tap 500 480; sleep 5; done
at() { echo "$((W*$1/1000)) $((H*$2/1000))"; }
tap 500 125; sleep 1; adb shell input motionevent DOWN $(at 300 864); for x in 330 360 400 440; do adb shell input motionevent MOVE $(at $x 864); sleep 0.3; done; sleep 1; shot 74-reel-soon
sleep 6; shot 74b-reel; adb shell input motionevent UP $(at 440 864); sleep 5; shot 74c-after-reel
# Two fingers, as the touch screen itself would tell of them.
adb shell getevent -pl | tr -d '\r' | grep -E 'add device|name:|MT_POSITION_X'
T=$(adb shell getevent -pl | tr -d '\r' | awk '/add device/{d=$NF} /name:/{n=$0} /ABS_MT_POSITION_X/{match($0,/max [0-9]+/); m=substr($0,RSTART+4,RLENGTH-4); if (!first) first=d" "m; if (n ~ /touch_1"/) {print d, m; done=1; exit}} END{if (!done) print first}'); echo "touch: $T"
set -- $T; if [ $# = 2 ]; then
  { echo "e() { sendevent $1 \$1 \$2 \$3; }"; for s in 0 1; do echo "e 3 47 $s; e 3 57 $((60+s)); e 3 53 $(( $2*(45+10*s)/100 )); e 3 54 $(( $2/2 )); e 3 58 100"; done; echo "e 1 330 1; e 0 0 0"
    for k in 1 2 3 4 5 6 7 8 9 10; do for s in 0 1; do echo "e 3 47 $s; e 3 53 $(( $2*(450+100*s+(2*s-1)*k*6)/1000 ))"; done; echo "e 0 0 0"; done
    echo "sleep 4"; for s in 0 1; do echo "e 3 47 $s; e 3 57 -1"; done; echo "e 1 330 0; e 0 0 0"; } > /tmp/two.sh
  adb push /tmp/two.sh /data/local/tmp/two.sh; adb shell sh /data/local/tmp/two.sh & sleep 6; shot 75-two-fingers; wait %+ 2>/dev/null; sleep 1; shot 75b-after
fi
sleep 6; tap 500 125; sleep 1; tap 625 925; sleep 2; tap 187 401; sleep 14; shot 76-file-window
B=($(find_word trial-words)); [ ${#B[@]} = 4 ] || B=($((W*60/1000)) $((H*440/1000)) $((W*80/1000)) $((H*452/1000))); echo "words at ${B[*]:-nowhere}"
[ ${#B[@]} = 4 ] && adb shell input tap $(((B[0]+B[2])/2)) $(((B[1]+B[3])/2)); sleep 7; shot 76b-own-words
tap 500 125; sleep 1; tap 121 51; sleep 3; shot 77-televisions; sleep 11; shot 77b-none-found
adb shell input keyevent BACK; sleep 2; adb shell input keyevent BACK; sleep 2; adb shell input keyevent BACK; sleep 1; adb shell input keyevent BACK; sleep 1
echo "CACHE"; adb shell "ls -la /data/data/com.mawj.rust/cache; du -sk /data/data/com.mawj.rust/cache $D"; adb shell rm -f $D/words.key; ls -l dist/mawj.apk
# The fonts: the page, one chosen, then one brought from a file through the system's own window.
adb push crates/app/faces/Tajawal-Bold.ttf /sdcard/Download/trial-font.ttf
adb shell content call --uri content://media/ --method scan_volume --arg external_primary >/dev/null 2>&1
adb shell am force-stop com.mawj.rust; sleep 1; adb shell am start -W -n com.mawj.rust/android.app.NativeActivity; sleep 8
tap 972 649; sleep 2; shot 28-settings; tap 781 474; sleep 1; shot 28b-look; tap 86 446; sleep 2; shot 29-fonts
tap 580 514; sleep 2; shot 30-font-chosen
tap 793 835; sleep 6; shot 31-file-window
adb shell input keyevent BACK; sleep 3; shot 32-back-from-files
tap 793 835; sleep 6
B=($(find_word trial-font)); echo "file at ${B[*]:-nowhere}"
[ ${#B[@]} = 4 ] && adb shell input tap $(((B[0]+B[2])/2)) $(((B[1]+B[3])/2)); sleep 5; shot 33-own-font
adb shell cat $D/faces.json; adb shell ls -l $D/faces
# The worlds: their page, the pale one with the home page in it, and back to the sea. Then a real list of badges, by its address.
adb shell am force-stop com.mawj.rust; sleep 1; adb shell am start -W -n com.mawj.rust/android.app.NativeActivity; sleep 10
tap 972 649; sleep 2; tap 781 474; sleep 1; tap 86 271; sleep 4; shot 34-worlds; tap 525 305; sleep 3; shot 34b-dawn
adb shell input keyevent BACK; sleep 1; tap 972 185; sleep 3; shot 34c-dawn-home
tap 972 649; sleep 2; tap 86 271; sleep 2; tap 200 480; sleep 3; adb shell input keyevent BACK; sleep 1; tap 972 185; sleep 3; shot 34d-galaxy-home
tap 972 649; sleep 2; tap 86 271; sleep 2; tap 781 305; sleep 2; adb shell input keyevent BACK; sleep 1
tap 86 533; sleep 2; tap 400 536; sleep 2; adb shell input text "https://raw.githubusercontent.com/leonevz/Elite-Badges/main/badges.json"; sleep 2; adb shell input keyevent 66; sleep 8; shot 35-badges
adb shell cat $D/settings.json; adb shell "head -c 300 $D/badges.json"; echo
# The add-ons: their page, one of them, a row switched off, another carried, and the home page after that.
adb shell am force-stop com.mawj.rust; sleep 1; adb shell am start -W -n com.mawj.rust/android.app.NativeActivity; sleep 12
tap 972 649; sleep 2; tap 781 299; sleep 3; shot 50-addons
tap 390 411; sleep 5; shot 51-addon-rows
tap 878 408; sleep 3
adb shell input draganddrop $((W*600/1000)) $((H*306/1000)) $((W*600/1000)) $((H*408/1000)) 2500; sleep 3; shot 52-addon-rows-changed
adb shell input keyevent BACK; sleep 1; tap 781 387; sleep 2; adb shell input swipe $((W*300/1000)) $((H*800/1000)) $((W*300/1000)) $((H*300/1000)) 400; sleep 2; shot 53-home-order
tap 972 185; sleep 4; adb shell input swipe $((W/2)) $((H*8/10)) $((W/2)) $((H*2/10)) 400; sleep 3; shot 54-home-after
adb shell cat $D/addons.json; echo
# Live channels, from the real lists over this machine's own network.
adb shell am force-stop com.mawj.rust; sleep 1; adb shell am start -W -n com.mawj.rust/android.app.NativeActivity; sleep 8
tap 972 416; sleep 5; shot 40-live; sleep 25; shot 41-live-later
tap 787 414; tap 641 414; tap 496 414; sleep 1; tap 872 202; sleep 3; shot 41b-favourites
adb shell input draganddrop $((W*836/1000)) $((H*415/1000)) $((W*545/1000)) $((H*415/1000)) 2500; sleep 2; shot 41c-favourites-moved
tap 802 202; sleep 3
tap 836 455; sleep 15; shot 42-live-split
tap 267 881; sleep 2; shot 42b-live-day; tap 267 881; sleep 1
tap 280 330; sleep 5; tap 500 125; sleep 1; shot 43-live-full
adb shell input swipe $((W*500/1000)) $((H*700/1000)) $((W*500/1000)) $((H*400/1000)) 300; sleep 15; shot 44-live-next
adb shell input keyevent HOME; sleep 4; adb shell am start -n com.mawj.rust/android.app.NativeActivity; sleep 20; shot 45-live-back-to-app
adb shell input keyevent BACK; sleep 3; shot 46-live-list-again
adb shell input keyevent BACK; sleep 3; shot 47-live-recent
tap 972 185; sleep 2; tap 972 416; sleep 15; shot 47b-live-entered-again; adb shell input keyevent BACK; sleep 2
tap 86 110; sleep 3; tap 864 513; sleep 12; shot 48-live-sources
adb shell input keyevent BACK; sleep 2; tap 668 202; sleep 25; shot 49-live-countries
echo "SEEN"; adb shell cat $D/live-seen.json | head -c 9000; echo
adb shell top -b -n 1 | head -9 | tail -3
adb shell am force-stop com.mawj.rust; adb shell rm -f $D/addons.json; adb shell am start -W -n com.mawj.rust/android.app.NativeActivity; sleep 9; first; sleep 9
# What can be done about a work: a rating, a list, sharing, the pictures, and more about it.
tap 895 582; sleep 2; tap 500 547; sleep 1; shot 80-rating; tap 723 844; sleep 2; shot 80b-rated
tap 740 582; sleep 2; shot 81-lists; adb shell input keyevent BACK; sleep 1
tap 698 582; sleep 12; shot 82-share; adb shell input keyevent BACK; sleep 2
slide 850 250; slide 850 250; sleep 3; shot 83-media; up; sleep 2; shot 84-saga; up; sleep 2; shot 84b-reviews
adb shell input keyevent BACK; sleep 2
# A series that goes on: the reminder of its next episode, with the system's question, and the message itself.
tap 972 340; sleep 4; tap 667 500; sleep 10; shot 85-series; tap 619 582; sleep 3; shot 85b-remind
tap 500 493; sleep 3; shot 85c-reminded
adb shell dumpsys alarm | grep -c "com.mawj.rust/.Reminder" || true
adb shell am broadcast -n com.mawj.rust/.Reminder --ei id 5 --es text "trial"; sleep 2; adb shell cmd statusbar expand-notifications; sleep 2; shot 85d-message; adb shell cmd statusbar collapse; sleep 1
up; sleep 2; shot 86-episodes; adb shell input keyevent BACK; sleep 2; tap 972 185; sleep 2
# A film that is free for everyone, from those who share it: asked about once, played, and quiet when it is left.
adb shell am force-stop com.mawj.rust; adb shell "rm -f $D/home.json $D/addons.json $D/downloads.json"; adb push /tmp/me.json $D/me.json
adb shell "chown \$(stat -c %u:%g $D) $D/me.json; restorecon $D/me.json"
adb shell am start -W -n com.mawj.rust/android.app.NativeActivity; sleep 12; first; sleep 6; tap 887 508; sleep 8; shot 89-sources-badges
tap 500 825; sleep 2; shot 90-torrent-ask; tap 667 862; sleep 3; shot 90b-waiting; sleep 20; shot 91-torrent-plays
tap 500 125; sleep 1; tap 600 935; sleep 2; tap 312 862; sleep 2; shot 91b-details; B; B; sleep 3; shot 92-torrent-left
U=$(adb shell pm list packages -U com.mawj.rust | grep -oE '[0-9]+$')
came() { adb shell dumpsys netstats --poll >/dev/null; adb shell dumpsys netstats detail | grep -A3 "uid=$U " | grep -oE 'rb=[0-9]+' | cut -d= -f2 | paste -sd+ | bc; }
echo "QUIET $U $(came)"; sleep 15; echo "QUIET $U $(came)"
# «حسابي», from what this walk has watched.
B; B; tap 972 89; sleep 9; shot 93-mine; up; shot 93b-mine-below; B
# The newer tools of the player: a moving picture, a subtitle laid by ear, the scene as the background, and the screen's own rate.
play() { adb shell am force-stop com.mawj.rust; sleep 1; adb shell am start -W -n com.mawj.rust/android.app.NativeActivity; sleep 11; first; sleep 6; tap 887 508; sleep 8; tap 111 384; sleep 16; }
more() { tap 500 125; sleep 1; tap 625 925; sleep 2; slide 875 500; }
play; more; shot 100-tools-more; tap 563 913; sleep 25; shot 100b-gif; adb shell ls -l /sdcard/Android/media/com.mawj.rust
touch /tmp/late; play; more; tap 815 913; sleep 9; shot 100c-by-ear; rm -f /tmp/late
more; tap 437 913; sleep 3; shot 100d-background; tap 920 736; sleep 6; adb shell dumpsys wallpaper | head -12; adb shell input keyevent HOME; sleep 3; shot 100e-home-screen
adb shell am force-stop com.mawj.rust; set_on() { for k in "$@"; do adb shell "sed -i 's/\"$k\":false/\"$k\":true/' $D/settings.json"; done; }
set_on smooth_motion match_rate; adb shell cat $D/settings.json; echo
play; shot 101-smooth; sleep 6; shot 101b-smooth-later; adb shell dumpsys SurfaceFlinger | grep -iE "frameRate|refresh-rate" | head -6
# The home page's own: the islands, what is coming, anime, the sagas, the ship; all from the real services.
adb shell am force-stop com.mawj.rust; set_on isles top_ten because next_row; adb shell "sed -i 's/\"smooth_motion\":true/\"smooth_motion\":false/' $D/settings.json"
adb push /tmp/me.json $D/me.json; adb shell "rm -f $D/home.json; chown \$(stat -c %u:%g $D) $D/me.json; restorecon $D/me.json"
adb shell am start -W -n com.mawj.rust/android.app.NativeActivity; sleep 16
down() { slide 875 375; sleep 1; }
down; shot 102-isles
tap 810 587; sleep 16; shot 103-soon; tap 729 221; sleep 3; shot 103b-soon-anime; B
tap 629 587; sleep 9; shot 104-anime; tap 827 400; sleep 14; shot 104b-anime-title; B; B
tap 444 587; sleep 22; shot 105-sagas; tap 883 488; sleep 6; shot 105b-saga; B; tap 806 222; sleep 14; shot 105c-worlds; tap 740 222; sleep 14; shot 105d-anime-sagas; tap 883 488; sleep 10; shot 105e-anime-saga; B; B
tap 262 587; sleep 3; shot 106-ship; B
tap 806 468; sleep 9; shot 107-houses; tap 810 587; sleep 9; shot 107b-house; B
tap 722 468; sleep 9; shot 107c-makers; tap 631 468; sleep 9; shot 107d-lands; tap 546 468; sleep 9; shot 107e-true
up; shot 108-ten; up; shot 108b
# What is followed, and what was watched, by their real numbers.
adb shell am force-stop com.mawj.rust; T=$(( $(date +%s) * 1000 ))
echo '{"guest":true,"profile":null,"addons":[],"choices":[],"progress":[{"content_id":"tt0096697","content_type":"series","video_id":"tt0096697:37:1","season":37,"episode":1,"position":1200000,"duration":1300000,"last_watched":'$T'},{"content_id":"tt1375666","content_type":"movie","video_id":"tt1375666","position":3000000,"duration":8800000,"last_watched":'$((T-9))'}]}' > /tmp/me-real.json
own /tmp/me-real.json; adb shell rm -f $D/home.json; adb shell am start -W -n com.mawj.rust/android.app.NativeActivity; sleep 25; down; shot 109-next; up 300; up 300; shot 109b-because
# The pages of what is joined to the app; the codes come from the services themselves.
adb shell am force-stop com.mawj.rust; own /tmp/me.json; adb shell am start -W -n com.mawj.rust/android.app.NativeActivity; sleep 10
tap 972 649; sleep 2; tap 781 223; sleep 2; shot 110-links; tap 78 578; sleep 8; shot 110b-trakt; B; tap 78 665; sleep 8; shot 110c-simkl; B; tap 78 752; sleep 4; shot 110d-anilist; B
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
own /tmp/me-fam.json; adb shell "rm -f $D/home.json $D/family.json"; adb shell "echo 0.20 > $D/version"
adb shell am start -W -n com.mawj.rust/android.app.NativeActivity; sleep 25; tap 315 541; sleep 2; shot 111-fresh; tap 727 779; sleep 2; shot 111a-home
tap 972 89; sleep 30; shot 111b-mine
tap 873 472; sleep 12; shot 112-time; B
tap 541 472; sleep 5; tap 156 750; sleep 1; tap 258 750; sleep 1; tap 330 750; sleep 3; tap 460 440; sleep 6; shot 113-compass; B
tap 376 472; sleep 7; tap 859 825; sleep 1; shot 114-ranks; tap 234 868; sleep 3; shot 114b-ranked; B
tap 210 472; sleep 7; shot 115-guess; tap 625 725; sleep 5; shot 115b-guessed; B
adb shell input swipe $((W*300/1000)) $((H*472/1000)) $((W*900/1000)) $((H*472/1000)) 900; sleep 2; tap 260 472; sleep 1; shot 116-private; tap 260 472; sleep 1
tap 95 472; sleep 16; shot 117-saver; tap 500 400; sleep 2
code() { for k in "416 409" "500 409" "584 409" "416 534"; do tap $k; sleep 1; done; sleep 2; }
tap 426 472; sleep 2; shot 118-pad; code; code; sleep 14; shot 118b-island; tap 800 480; sleep 12; shot 118c-kids-title; B; tap 972 89; sleep 2; shot 118d-out; B
adb shell cat $D/family.json; echo; adb shell cat $D/evenings.json; echo; adb shell dumpsys alarm | grep -A3 "com.mawj.rust" | grep -iE "when|origWhen|RTC" | head -12
# The hours of the children end while a film is on.
adb shell am force-stop com.mawj.rust; sleep 1
python3 - <<'P'
import json,subprocess,time
f=json.loads(subprocess.check_output(["adb","shell","cat","/data/data/com.mawj.rust/files/family.json"]))
day=subprocess.check_output(["adb","shell","date","+%Y-%m-%d"]).decode().strip()
k=f["rooms"]["guest"]["kids"];k.update(limit=30,day=day,used=1788,opened=["movie1"]);json.dump(f,open("/tmp/family.json","w"))
m=json.load(open("/tmp/me.json"));m["library"]=[{"title":{"id":"movie1","kind":"movie","name":"Trial 1"},"added_at":1,"local":True,"removed":False}];json.dump(m,open("/tmp/me-kids.json","w"))
P
own /tmp/me-kids.json; adb push /tmp/family.json $D/family.json; adb shell "chown \$(stat -c %u:%g $D) $D/family.json; restorecon $D/family.json"
adb shell am start -W -n com.mawj.rust/android.app.NativeActivity; sleep 10; tap 972 339; sleep 3; shot 119-kids-library; tap 824 500; sleep 7; shot 119b; tap 887 508; sleep 8; tap 111 384; sleep 32; shot 119c-rest
adb shell am force-stop com.mawj.rust; adb shell rm -f $D/family.json; own /tmp/me-fam.json; adb shell am start -W -n com.mawj.rust/android.app.NativeActivity; sleep 12
tap 972 649; sleep 2; tap 781 223; sleep 2; slide 875 500; shot 120-copy; tap 66 697; sleep 3; shot 120b-copied; adb shell ls -l /sdcard/Download
tap 781 485; sleep 2; slide 875 300; shot 120c-looks
adb shell am force-stop com.mawj.rust; adb shell am start -W -n com.mawj.rust/android.app.NativeActivity; sleep 6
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
  sheet 14$n "trim=start=3.4,setpts=PTS-STARTPTS,fps=3"; adb logcat -d -s Mawj:V | grep "opener $n"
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
head -40 shots/gfx.txt; cat shots/log.txt | tail -140
adb shell pidof com.mawj.rust || { echo "::error::التطبيق توقّف على الجهاز الافتراضي"; exit 1; }
