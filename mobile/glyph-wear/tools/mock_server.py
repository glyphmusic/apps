"""A small stand-in for the Glyph server, for testing the watch app on the
emulator without a real account. It speaks the same JSON as glyph-server for
the calls the watch makes (sign-in code, token refresh, playback poll and
commands) and fakes a few Glyph apps of the account: a phone that plays, a
computer that is paused, a laptop that is offline and one in a Jam.

    python tools/mock_server.py            # listens on 127.0.0.1:8799
    ./gradlew assembleDebug -PglyphServer=http://10.0.2.2:8799

Control it with GET /mock/approve (approve the shown code),
/mock/expire (let the code run out), /mock/empty (no other devices),
/mock/drop (cut every app call, like no network; /mock/reset ends it),
/mock/reset. Only the Python standard library is needed.
"""
import io
import json
import struct
import sys
import threading
import time
import zlib
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

PORT = int(sys.argv[1]) if len(sys.argv) > 1 else 8799

TRACKS = [
    {"id": "t1", "source": "audius", "title": "Neon Rivers", "artist": "Mira Vale", "duration_ms": 214000, "cover": (255, 95, 210), "cover2": (60, 20, 120)},
    {"id": "t2", "source": "audius", "title": "Paper Satellites", "artist": "The Quiet Hours", "duration_ms": 187000, "cover": (90, 200, 255), "cover2": (10, 40, 90)},
    {"id": "t3", "source": "jamendo", "title": "A Very Long Song Title That Has To Scroll Across", "artist": "Lumen & The Static Choir", "duration_ms": 263000, "cover": (255, 180, 70), "cover2": (120, 30, 20)},
    {"id": "t4", "source": "archive", "title": "Slow Orbit", "artist": "Kaito Ren", "duration_ms": 198000, "cover": (120, 255, 170), "cover2": (10, 70, 60)},
]


def png(c1, c2, size=240):
    """A diagonal gradient cover with a soft circle, as PNG bytes."""
    rows = []
    for y in range(size):
        row = bytearray([0])
        for x in range(size):
            t = (x + y) / (2 * size)
            dx, dy = x - size * 0.62, y - size * 0.38
            ring = max(0.0, 1 - abs((dx * dx + dy * dy) ** 0.5 - size * 0.22) / 10)
            for i in range(3):
                v = c1[i] * (1 - t) + c2[i] * t
                v = v + (255 - v) * ring * 0.55
                row.append(int(max(0, min(255, v))))
        rows.append(bytes(row))
    raw = b"".join(rows)

    def chunk(tag, data):
        return struct.pack(">I", len(data)) + tag + data + struct.pack(">I", zlib.crc32(tag + data) & 0xFFFFFFFF)

    return b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", size, size, 8, 2, 0, 0, 0)) + chunk(b"IDAT", zlib.compress(raw, 6)) + chunk(b"IEND", b"")


COVERS = {t["id"]: png(t["cover"], t["cover2"]) for t in TRACKS}


def track(i):
    t = TRACKS[i % len(TRACKS)]
    return {"id": t["id"], "source": t["source"], "title": t["title"], "artist": t["artist"],
            "duration_ms": t["duration_ms"], "cover_url": f"/cover/{t['id']}.png"}


class Fake:
    def __init__(self, id, name, platform, online=True, available=True, index=0, playing=False, pos=0, volume=0.6, has_track=True):
        self.id, self.name, self.platform = id, name, platform
        self.online, self.available = online, available
        self.index, self.playing, self.volume, self.has_track = index, playing, volume, has_track
        self.pos, self.at = pos, time.time()

    def position(self):
        p = self.pos + ((time.time() - self.at) * 1000 if self.playing else 0)
        d = TRACKS[self.index % len(TRACKS)]["duration_ms"]
        if p >= d:  # next song by itself
            self.index += 1
            self.pos, self.at = 0, time.time()
            p = 0
        return int(p)

    def state(self):
        s = {"acknowledgements": True, "playing": self.playing, "position_ms": self.position(),
             "volume": self.volume, "available": self.available}
        if self.has_track:
            s["track"] = track(self.index)
            s["duration_ms"] = TRACKS[self.index % len(TRACKS)]["duration_ms"]
        return s

    def command(self, c):
        a = c.get("action")
        now_pos = self.position()
        if a == "play":
            self.playing = True
        elif a == "pause":
            self.playing = False
        elif a == "next":
            self.index += 1
            now_pos = 0
        elif a == "previous":
            if now_pos > 3000:
                now_pos = 0
            else:
                self.index = (self.index - 1) % len(TRACKS)
                now_pos = 0
        elif a == "seek":
            now_pos = int(c.get("position_ms", 0))
        elif a == "volume":
            self.volume = float(c.get("volume", self.volume))
        self.pos, self.at = now_pos, time.time()


class World:
    def __init__(self):
        self.reset()

    def reset(self):
        self.approved = False
        self.expired = False
        self.drop = False
        self.watch_id = "watch1"
        self.devices = [
            Fake("phone1", "Pixel 9", "android", index=0, playing=True, pos=62000, volume=0.7),
            Fake("desk1", "Desktop", "windows", index=1, playing=False, pos=95000, volume=0.45),
            Fake("mac1", "MacBook Air", "macos", online=False),
            Fake("jam1", "Living room PC", "linux", available=False, index=3, playing=True, pos=20000),
        ]

    def outputs(self):
        out = [{"device": {"id": self.watch_id, "name": "Galaxy Watch7", "platform": "wearos", "created_at": 0, "last_seen": 0, "current": True},
                "online": True, "state": {"playing": False, "position_ms": 0, "volume": 0, "available": False}}]
        for d in self.devices:
            out.append({"device": {"id": d.id, "name": d.name, "platform": d.platform, "created_at": 0, "last_seen": 0, "current": False},
                        "online": d.online, "state": d.state() if d.online else {"playing": False, "position_ms": 0, "volume": 0, "available": False}})
        return out


W = World()
LOCK = threading.Lock()

SESSION = {"access_token": "test-access", "refresh_token": "test-refresh", "access_expires_in_s": 3600,
           "device_id": "watch1", "account": {"id": "u1", "handle": "mira", "device_limit": 10}}


class H(BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"

    def log_message(self, fmt, *args):
        sys.stderr.write("%s %s\n" % (self.command, self.path))

    def send(self, status, body, ctype="application/json"):
        data = body if isinstance(body, bytes) else json.dumps(body).encode()
        self.send_response(status)
        self.send_header("Content-Type", ctype)
        self.send_header("Content-Length", str(len(data)))
        self.end_headers()
        self.wfile.write(data)

    def body(self):
        n = int(self.headers.get("Content-Length") or 0)
        return json.loads(self.rfile.read(n) or b"{}")

    def authed(self):
        if self.headers.get("Authorization") != "Bearer test-access":
            self.send(401, {"code": "unauthorized", "message": "sign in again"})
            return False
        return True

    def do_GET(self):
        with LOCK:
            p = self.path.split("?")[0]
            if p.startswith("/cover/"):
                c = COVERS.get(p[len("/cover/"):].removesuffix(".png"))
                return self.send(200, c, "image/png") if c else self.send(404, {"code": "not_found"})
            if p == "/mock/approve":
                W.approved = True
                return self.send(200, {"ok": True})
            if p == "/mock/expire":
                W.expired = True
                return self.send(200, {"ok": True})
            if p == "/mock/drop":
                W.drop = True
                return self.send(200, {"ok": True})
            if p == "/mock/empty":
                W.devices = []
                return self.send(200, {"ok": True})
            if p == "/mock/reset":
                W.reset()
                return self.send(200, {"ok": True})
            if p == "/v1/health":
                return self.send(200, {"server_version": "mock", "protocol_version": 1, "accounts": True})
            if p == "/v1/devices/playback/live":
                return self.send(404, {"code": "not_found", "message": "playback push unavailable"})
            self.send(404, {"code": "not_found", "message": p})

    def do_POST(self):
        with LOCK:
            p = self.path.split("?")[0]
            if W.drop:  # hang up without an answer, like a lost connection
                self.close_connection = True
                self.connection.shutdown(2)
                return
            b = self.body()
            if p == "/v1/account/login/start":
                W.approved, W.expired = False, False
                return self.send(200, {"login_id": "l1", "poll_secret": "s1", "user_code": "K7PX-2QMD",
                                       "url": "https://glyph.my/login?code=K7PX-2QMD", "expires_in_s": 600})
            if p == "/v1/account/login/poll":
                if W.expired:
                    return self.send(200, {"status": "expired"})
                if W.approved:
                    return self.send(200, {"status": "done", "session": SESSION})
                return self.send(200, {"status": "pending"})
            if p == "/v1/account/token/refresh":
                return self.send(200, SESSION)
            if not self.authed():
                return
            if p == "/v1/devices/playback/poll":
                return self.send(200, {"devices": W.outputs(), "commands": [], "deliveries": []})
            if p == "/v1/devices/playback/command":
                d = next((d for d in W.devices if d.id == b.get("target")), None)
                if d is None:
                    return self.send(404, {"code": "not_found", "message": "device is not in this account"})
                if not d.online or not d.available:
                    return self.send(409, {"code": "device_unavailable", "message": "device is offline or busy"})
                d.command(b.get("command", {}))
                return self.send(200, {"id": None})
            if p == "/v1/devices/self/signout":
                return self.send(200, {})
            self.send(404, {"code": "not_found", "message": p})


if __name__ == "__main__":
    print(f"mock glyph server on http://127.0.0.1:{PORT}", flush=True)
    ThreadingHTTPServer(("127.0.0.1", PORT), H).serve_forever()
