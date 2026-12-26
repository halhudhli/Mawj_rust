#!/usr/bin/env bash
# Makes the film the virtual tablet plays: moving bars with a clock, two languages, one subtitle.
set -euo pipefail
mkdir -p /tmp/sample; cd /tmp/sample
printf '1\n00:00:01,000 --> 00:07:00,000\nA line from inside the file\n' > e.srt
# Someone «speaks» at known times, so that a subtitle that comes late can be laid over it by ear.
python3 - <<'P'
import array, math, random, wave
rate, sound = 16000, array.array("h", bytes(2 * 16000 * 420))
clock = lambda t: "%02d:%02d:%06.3f" % (t // 3600, t // 60 % 60, t % 60)
late, luck, b = [], random.Random(3), 2.0
for i in range(75):
    a = b + luck.choice([0.2, 0.5, 1.1, 3.0, 6.0]) * luck.uniform(0.7, 1.3); b = a + luck.uniform(0.9, 3.6)
    if b > 414: break
    for n in range(int(a * rate), int(b * rate)): sound[n] = int(9000 * math.sin(n * 0.35) * (0.6 + 0.4 * math.sin(n * 0.0016)))
    late.append(f"{i + 1}\n{clock(a + 4.6)} --> {clock(b + 4.6)}\nسطر {i + 1}\n".replace(".", ","))
w = wave.open("voice.wav", "wb"); w.setnchannels(1); w.setsampwidth(2); w.setframerate(rate); w.writeframes(sound.tobytes()); w.close()
open("late.srt", "w").write("\n".join(late))
P
ffmpeg -v error -y -f lavfi -i testsrc2=s=1920x1080:r=24:d=420 -i voice.wav -f lavfi -i sine=300:d=420 -i e.srt \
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
