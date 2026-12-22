"""A tiny add-on for trying the app: one film, one series, their sources and subtitles."""
import json, os
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

HERE = "http://10.0.2.2:8099"
FILM = "/tmp/sample/film.mkv"
ABOUT = "A lighthouse keeper finds a map drawn on the back of a letter that never arrived."
def title(kind, i): return {"id": f"{kind}{i}", "type": kind, "name": f"Trial {i}", "description": ABOUT, "releaseInfo": "2025", "imdbRating": "8.1", "runtime": "3 min", "genres": ["Drama", "Mystery"]}
def answer(p):
    kind = "series" if "/series/" in p else "movie"
    if "/catalog/" in p: return {"metas": [title(kind, i) for i in range(1, 13)]}
    if "/meta/" in p:
        m = title(kind, p.split("/")[-1][len(kind):-5])
        if kind == "series": m["videos"] = [{"id": f"{m['id']}:1:{e}", "season": 1, "episode": e, "name": f"Part {e}", "released": "2025-01-01T00:00:00Z"} for e in range(1, 7)]
        return {"meta": m}
    if "/stream/" in p: return {"streams": [{"name": "Trial 1080p", "title": "Trial.1080p.WEB-DL.x264 120 MB", "url": HERE + "/film.mkv", "behaviorHints": {"bingeGroup": "t"}}, {"name": "Trial", "title": "720p dead link", "url": HERE + "/gone.mkv"}]}
    if "/subtitles/" in p: return {"subtitles": [{"id": "1", "url": HERE + "/ar.srt", "lang": "ara"}]}
    if "manifest" in p: return {"id": "trial", "name": "Trial", "types": ["movie", "series"], "resources": ["catalog", "meta", "stream", "subtitles"], "catalogs": [{"type": k, "id": "all", "name": "Popular"} for k in ("movie", "series")]}

class Handler(BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"
    def log_message(self, *a): pass
    def send(self, code, body, **more):
        self.send_response(code)
        for k, v in more.items(): self.send_header(k.replace("_", "-"), v)
        self.send_header("content-length", str(len(body))); self.end_headers(); self.wfile.write(body)
    def do_GET(self):
        p = self.path
        print("ASKED", self.client_address[1], p, self.headers.get("range"), self.headers.get("connection"), self.headers.get("user-agent"), flush=True)
        if p == "/film.mkv":
            size = os.path.getsize(FILM); r = self.headers.get("range"); at = int(r[6:].split("-")[0]) if r else 0
            self.send_response(206 if r else 200); self.send_header("accept-ranges", "bytes"); self.send_header("content-length", str(size - at))
            if r: self.send_header("content-range", f"bytes {at}-{size - 1}/{size}")
            self.end_headers()
            try:
                with open(FILM, "rb") as f:
                    f.seek(at)
                    while part := f.read(1 << 18): self.wfile.write(part)
            except OSError: pass
        elif p == "/ar.srt": self.send(200, "1\n00:00:01,000 --> 00:03:00,000\nانطفأت أنوار الميناء، ولم يبقَ إلا الموج.\n".encode())
        else:
            a = answer(p)
            self.send(200 if a else 404, json.dumps(a or {}).encode(), content_type="application/json")

ThreadingHTTPServer(("0.0.0.0", 8099), Handler).serve_forever()
