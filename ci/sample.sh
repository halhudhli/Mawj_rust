#!/usr/bin/env bash
# Makes the film the virtual tablet plays: moving bars with a clock, two languages, one subtitle.
set -euo pipefail
mkdir -p /tmp/sample; cd /tmp/sample
printf '1\n00:00:01,000 --> 00:03:00,000\nA line from inside the file\n' > e.srt
ffmpeg -v error -y -f lavfi -i testsrc2=s=1920x1080:r=24:d=180 -f lavfi -i sine=440:d=180 -f lavfi -i sine=300:d=180 -i e.srt \
  -map 0 -map 1 -map 2 -map 3 -c:v libx264 -preset ultrafast -pix_fmt yuv420p -g 48 -c:a aac -c:s srt \
  -metadata:s:a:0 language=eng -metadata:s:a:1 language=ara -metadata:s:s:0 language=eng film.mkv
ls -lh film.mkv
