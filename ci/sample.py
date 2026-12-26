"""A tiny add-on for trying the app: one film, one series, their sources and subtitles."""
import json, os
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

HERE = "http://10.0.2.2:8099"
# The film itself comes from nginx, a server like those the real sources use.
FILMS = "http://10.0.2.2:8098"
LATE = "/tmp/sample/late.srt"
ABOUT = "A lighthouse keeper finds a map drawn on the back of a letter that never arrived."
def title(kind, i): return {"id": f"{kind}{i}", "type": kind, "name": f"Trial {i}", "description": ABOUT, "releaseInfo": "2025", "imdbRating": "8.1", "runtime": "3 min", "genres": ["Drama", "Mystery"]}
def answer(p):
    kind = "series" if "/series/" in p else "movie"
    if "/catalog/movie/gone" in p: return None
    if "/catalog/movie/bare" in p: return {"metas": []}
    if "/catalog/" in p: return {"metas": [title(kind, i) for i in range(1, 13)]}
    if "/meta/" in p:
        m = title(kind, p.split("/")[-1][len(kind):-5])
        if kind == "series": m["videos"] = [{"id": f"{m['id']}:1:{e}", "season": 1, "episode": e, "name": f"Part {e}", "released": "2025-01-01T00:00:00Z"} for e in range(1, 7)]
        m["cast"] = ["Tom Hanks", "Bae Doona"]
        # Real works stand behind the first of each, to see their people and facts come over the network.
        real = {"movie1": "tt0109830", "series1": "tt0903747", "movie2": "tt0190332", "series2": "tt0096697"}.get(m["id"])
        if real: m["imdb_id"] = real
        # A film that is told in Chinese only, and one in English.
        if m["id"] == "movie2": m.update({"name": "红衣归来", "description": "多年之后，赵曦回到这座城市，为父亲复仇，却发现自己陷入两个帮派之间的争斗。", "director": ["张艺谋"], "cast": ["章子怡", "Bae Doona", "송강호"]})
        return {"meta": m}
    if "/stream/" in p: return {"streams": [{"name": "Trial 1080p", "title": "Trial.1080p.WEB-DL.x264 120 MB", "url": FILMS + "/film.mkv", "behaviorHints": {"bingeGroup": "t"}}, {"name": "Trial", "title": "720p dead link", "url": FILMS + "/gone.mkv"}, {"name": "Free film", "title": "Sintel.1080p.x264\n👤 90 💾 0.13 GB", "infoHash": "08ada5a7a6183aae1e09d831df6748d566095a10"}]}
    if "/subtitles/" in p: return {"subtitles": [{"id": "1", "url": HERE + "/ar.srt", "lang": "ara"}]}
    if "manifest" in p: return {"id": "trial", "name": "Trial", "types": ["movie", "series"], "resources": ["catalog", "meta", "stream", "subtitles"], "catalogs": [{"type": k, "id": "all", "name": "Popular", "extra": [{"name": "search"}]} for k in ("movie", "series")] + [{"type": "movie", "id": "gone", "name": "Lost"}, {"type": "movie", "id": "bare", "name": "Bare"}]}

class Handler(BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"
    def log_message(self, *a): pass
    def send(self, code, body, **more):
        self.send_response(code)
        for k, v in more.items(): self.send_header(k.replace("_", "-"), v)
        self.send_header("content-length", str(len(body))); self.end_headers(); self.wfile.write(body)
    def do_GET(self):
        p = self.path
        if p == "/ar.srt" and os.path.exists("/tmp/late"): self.send(200, open(LATE, "rb").read())
        elif p == "/ar.srt": self.send(200, "1\n00:00:01,000 --> 00:07:00,000\nانطفأت أنوار الميناء، ولم يبقَ إلا الموج.\n".encode())
        else:
            a = answer(p)
            self.send(200 if a else 404, json.dumps(a or {}).encode(), content_type="application/json")

ThreadingHTTPServer(("0.0.0.0", 8099), Handler).serve_forever()
