"""Local site for scripts/check-chromium.sh. Started twice, on two ports, so one page can frame another origin."""

import http.server
import sys
import time

INDEX = """<!doctype html><html><head><meta charset="utf-8"><title>Engine check</title>
<style>body{margin:0;font:16px sans-serif} #wide{width:100%;height:20px;background:#0a0} #tall{height:2600px}
@media (prefers-color-scheme: dark){body{background:#222;color:#eee}}</style></head><body>
<h1 id="top">Engine check</h1><div id="wide"></div>
<form id="login" onsubmit="event.preventDefault();window.submitted=1"><input id="user" name="user" autocomplete="username">
<input id="pass" type="password" autocomplete="current-password"><button id="go">Sign in</button></form>
<input id="text" aria-label="Text"><textarea id="area" aria-label="Area"></textarea>
<select id="pick" aria-label="Pick"><option>one</option><option>two</option></select>
<button id="count" onclick="window.n=(window.n||0)+1;this.textContent='clicked '+n">Count</button>
<a id="popup" href="/second" target="_blank">Popup</a> <a id="next" href="/second">Next</a>
<a id="file" href="/report.bin" download>Download</a>
<iframe id="other" src="http://localhost:OTHER/frame" width="300" height="60"></iframe>
<div id="tall"></div><p id="end">End of page</p>
<script>
console.log("hello from the page"); console.error("an error");
document.cookie="plain=1; path=/"; localStorage.kept="yes"; fetch("/api").then(r=>r.json()).then(d=>window.api=d);
document.getElementById("text").addEventListener("keydown", e => window.lastKey = e.key + ":" + e.isTrusted);
</script></body></html>"""
FRAME = """<!doctype html><title>Frame</title><button id="inner">Inner</button>
<script>navigator.credentials && navigator.credentials.get({publicKey:{challenge:new Uint8Array(16)}})
.then(()=>parent.postMessage("passkey:allowed","*"), e=>parent.postMessage("passkey:"+e.name,"*"));</script>"""


class Handler(http.server.BaseHTTPRequestHandler):
    def do_GET(self):
        path = self.path.split("?")[0]
        kind, extra, status = "text/html; charset=utf-8", [], 200
        if path == "/":
            body = INDEX.replace("OTHER", OTHER)
            extra = [("Set-Cookie", "secret=2; HttpOnly; Path=/")]
        elif path == "/second":
            body = "<!doctype html><title>Second</title><h1>Second page</h1>"
        elif path == "/frame":
            body = FRAME
        elif path == "/api":
            body, kind = '{"ok":true}', "application/json"
        elif path == "/report.bin":
            body, kind = "data" * 500, "application/octet-stream"
            extra = [("Content-Disposition", 'attachment; filename="report.bin"')]
        elif path == "/slow":
            time.sleep(1.5)
            body = "<!doctype html><title>Slow</title>slow"
        else:
            status, body = 404, "<!doctype html><title>Missing</title>missing"
        data = body.encode()
        try:
            self.send_response(status)
            self.send_header("Content-Type", kind)
            self.send_header("Content-Length", str(len(data)))
            for name, value in extra:
                self.send_header(name, value)
            self.end_headers()
            self.wfile.write(data)
        except (BrokenPipeError, ConnectionResetError):
            pass

    def log_message(self, *args):
        pass


PORT, OTHER = int(sys.argv[1]), sys.argv[2]
http.server.ThreadingHTTPServer(("127.0.0.1", PORT), Handler).serve_forever()
