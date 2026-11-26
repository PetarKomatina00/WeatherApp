"""Counted, delayed OpenWeather substitute. Standard library only."""

import json
import threading
import time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from urllib.parse import parse_qs, urlsplit


class Provider(BaseHTTPRequestHandler):
    calls = {}
    lock = threading.Lock()

    def log_message(self, *_):
        # Never print the request query (it contains appid).
        pass

    def respond(self, status, body):
        encoded = json.dumps(body).encode()
        self.send_response(status)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(encoded)))
        self.end_headers()
        self.wfile.write(encoded)

    def do_GET(self):
        url = urlsplit(self.path)
        if url.path == "/health":
            return self.respond(200, {"ready": True})
        if url.path == "/calls":
            with self.lock:
                snapshot = dict(self.calls)
            return self.respond(200, snapshot)
        if url.path != "/weather":
            return self.respond(404, {})
        query = parse_qs(url.query)
        if query.get("appid") != ["integration-test-only"] or query.get("units") != ["metric"]:
            return self.respond(400, {"error": "Invalid test provider parameters"})
        city = query.get("q", [""])[0]
        with self.lock:
            self.calls[city] = self.calls.get(city, 0) + 1
        # Make overlapping cold-cache requests observable.
        time.sleep(1.5)
        self.respond(200, {
            "id": 123, "name": city, "cod": 200, "timezone": 0,
            "coord": {"lon": 20.0, "lat": 44.0},
            "sys": {"sunrise": 100, "sunset": 200},
            "main": {"temp": 21.5, "feels_like": 20.0, "temp_min": 19.0,
                     "temp_max": 23.0, "humidity": 55},
        })


if __name__ == "__main__":
    ThreadingHTTPServer(("0.0.0.0", 8080), Provider).serve_forever()
