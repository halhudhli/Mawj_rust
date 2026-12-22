#!/usr/bin/env bash
# Makes the film the virtual tablet plays: moving bars with a clock, two languages, one subtitle.
set -euo pipefail
mkdir -p /tmp/sample; cd /tmp/sample
printf '1\n00:00:01,000 --> 00:07:00,000\nA line from inside the file\n' > e.srt
ffmpeg -v error -y -f lavfi -i testsrc2=s=1920x1080:r=24:d=420 -f lavfi -i sine=440:d=420 -f lavfi -i sine=300:d=420 -i e.srt \
  -map 0 -map 1 -map 2 -map 3 -c:v libx264 -preset ultrafast -crf 31 -pix_fmt yuv420p -g 48 -c:a aac -c:s srt \
  -metadata:s:a:0 language=eng -metadata:s:a:1 language=ara -metadata:s:s:0 language=eng film.mkv
ls -lh film.mkv
cat > nginx.conf <<'N'
pid /tmp/sample/nginx.pid; error_log /tmp/sample/error.log;
events {}
http { access_log off; client_body_temp_path /tmp/sample/b; proxy_temp_path /tmp/sample/p; fastcgi_temp_path /tmp/sample/f; uwsgi_temp_path /tmp/sample/u; scgi_temp_path /tmp/sample/s; server { listen 8098; root /tmp/sample; } }
N
nginx -c /tmp/sample/nginx.conf
curl -sI http://127.0.0.1:8098/film.mkv | head -3
