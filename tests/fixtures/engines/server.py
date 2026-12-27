"""Local site for scripts/check-chromium.sh and scripts/check-popup.sh. Started twice, on two ports, so one page can
frame or open another origin."""

import pathlib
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
<iframe id="other" src="http://localhost:OTHER/frame" allow="publickey-credentials-get" width="300" height="60"></iframe>
<div id="tall"></div><p id="end">End of page</p>
<script>
console.log("hello from the page"); console.error("an error");
document.cookie="plain=1; path=/"; localStorage.kept="yes"; fetch("/api").then(r=>r.json()).then(d=>window.api=d);
document.getElementById("text").addEventListener("keydown", e => window.lastKey = e.key + ":" + e.isTrusted);
</script></body></html>"""
FRAME = """<!doctype html><title>Frame</title><button id="inner">Inner</button>
<script>const start = performance.now(), late = () => performance.now() - start > 1000 ? " late" : "";
const gate = navigator.credentials && String(navigator.credentials.get).includes("[native code]") ? " not gated" : "";
navigator.credentials && navigator.credentials.get({publicKey:{challenge:new Uint8Array(16),timeout:5000}})
.then(()=>parent.postMessage("passkey:allowed","*"), e=>parent.postMessage("passkey:"+e.name+gate+late(),"*"));</script>"""

# Opens windows in every way a site does. `http://localhost:OTHER` is another site than `http://127.0.0.1:PORT`.
POPUP = """<!doctype html><html><head><meta charset="utf-8"><title>Shop</title>
<style>body{margin:0;font:16px sans-serif} button,a{display:block;width:220px;height:30px;margin:4px}</style></head><body>
<h1 style="margin:0;height:40px">Shop</h1>
<button id="signin" onclick="signin('SITE/idp')">Sign in</button>
<button id="near" onclick="signin('/idp')">Sign in on this site</button>
<button id="two" onclick="open('/child?1','one','width=300,height=300');open('/child?2','two','width=300,height=300')">Two</button>
<button id="late" onclick="fetch('/api').then(()=>{w=open('/child?late','late','width=400,height=300')})">After a request</button>
<button id="blank" onclick="w=open('','blank','width=400,height=300');w.document.body.innerHTML='<p id=made>made here</p>'">Preview</button>
<button id="many" onclick="got=[];for(let i=0;i<8;i++)got.push(open('/child?m'+i,'m'+i,'width=300,height=300')!==null)">Many</button>
<form action="/child" method="post" target="posted" onsubmit="w=open('','posted','width=400,height=300')"><button id="post">Post</button></form>
<a id="opener" href="/child?opener" target="_blank" rel="opener">With opener</a>
<a id="noopener" href="/child?noopener" target="_blank">Without opener</a>
<input id="secret"><p id="out"></p>
<script>
let w, got = [];
document.cookie = "shop=1; path=/";
function signin(url) { w = open(url, "signin", "popup,width=420,height=360"); }
if (location.search === "?auto") { // Nobody clicked.
  open("/child?load", "load"); open("/child?popup", "popup", "width=300,height=300");
  setTimeout(() => open("/child?timer", "timer"), 1500);
}
if (location.search === "?framed") // Shows a frame of the site that its pop-up is on.
  document.body.append(Object.assign(document.createElement("iframe"), { src: "SITE/child?frame" }));
addEventListener("message", e => { document.getElementById("out").textContent = e.origin + " " + e.data; });
</script></body></html>"""
IDP = """<!doctype html><html><head><meta charset="utf-8"><title>Account</title>
<style>body{margin:24px;font:16px sans-serif} input,button{display:block;margin:8px 0;height:30px;width:240px}</style></head><body>
<h2>Sign in to Shop</h2><input id="user" autocomplete="username" aria-label="User"><button id="go">Continue</button>
<script>document.getElementById("go").onclick = () => {
  window.opener.postMessage("signed in as " + document.getElementById("user").value, "*"); window.close();
};</script></body></html>"""
CHILD = """<!doctype html><title>Child</title><p id="has"></p><p id="cookie"></p>
<script>if (location.search === "?disown") opener = null; // As a page that hides its link does.
has.textContent = "opener " + (window.opener !== null); cookie.textContent = "cookie " + document.cookie;
if (location.search === "?frame") // Late enough that the click behind the message is over.
  onmessage = () => setTimeout(() => open("/child?advert", "advert", "width=300,height=300"), 1500);</script>"""

# Passkey requests from every kind of document a site can make. Served as `localhost`, because a passkey needs a name;
# `127.0.0.1` is then another site. Each answer has to be `refused`: NotAllowedError with the text of a refusal (the
# engine has others, such as for a page without focus), and at once. The engine and cozzle's script refuse alike, so each
# document also says whether the script is there. With `engine` in the address the page is for an app without the script:
# only the engine refuses there, and an address without a name would fail for another reason.
ASK = """<!doctype html><title>Ask</title><script>
const param = new URLSearchParams(location.search), at = (host, path) => `http://${host}:${location.port}${path}`;
const engine = param.has("engine"), isGated = scope => !String(scope.CredentialsContainer.prototype.get).includes("[native code]");
const refusal = "The operation either timed out or was not allowed.";
const key = () => ({ challenge: new Uint8Array(16), timeout: 3500 });
const ask = async (scope, name, options = { publicKey: key() }) => {
  if (engine === isGated(scope)) return top.postMessage({ name, answer: engine ? "still gated" : "not gated" }, "*");
  const start = performance.now(), wait = new Promise(done => setTimeout(done, 4000, "no answer"));
  const request = scope.navigator.credentials.get(options);
  const answer = await Promise.race([request.then(() => "allowed", e => e.message.startsWith(refusal) ? e.name : e + ""), wait]);
  const quick = performance.now() - start < 1000;
  top.postMessage({ name, answer: answer === "NotAllowedError" && quick ? "refused" : answer + (quick ? "" : " late") }, "*");
};
const frame = (src, name) => document.body.append(Object.assign(document.createElement("iframe"),
  { src, name: name || "", allow: "publickey-credentials-get *" }));
</script><body><script>
if (param.get("inner")) frame(at(param.get("inner"), "/ask?name=" + param.get("name") + (engine ? "&engine" : "")));
else if (param.has("names")) { // Elements with the names that cozzle uses.
  const names = Object.assign(document.createElement("iframe"),
    { src: "/names", sandbox: "allow-same-origin", allow: "publickey-credentials-get" });
  names.onload = () => ask(names.contentWindow, param.get("name"));
  document.body.append(names);
} else ask(window, param.get("name"));
</script></body>"""
PASSKEYS = ASK.split("</script><body>")[0] + """
const answers = {}, wanted = param.has("named") || param.has("window") ? 1 : engine ? 4 : 7;
addEventListener("message", e => {
  answers[e.data.name] = e.data.answer;
  if (Object.keys(answers).length < wanted) return;
  window.answers = Object.keys(answers).sort().map(name => name + "=" + answers[name]).join(" ");
  document.body.append(Object.assign(document.createElement("p"), { id: "done", textContent: "done" }));
});
const gated = engine ? ask : (scope, name) => postMessage({ name, answer: isGated(scope) ? "refused" : "not gated" });
const other = engine ? "other.localhost" : "127.0.0.1", mark = engine ? "&engine" : "";
onload = () => {
  if (param.has("named")) { // A frame with this name hides the page's document from frames of other sites.
    frame("about:blank", "document");
    return frame(at("127.0.0.1", "/ask?name=named"));
  }
  if (param.has("window")) return gated(open("", "made", "width=300,height=200"), "window");
  ask(window, "page");
  frame(at(other, "/ask?name=other" + mark));
  frame(at(other, "/ask?name=nested&inner=localhost" + mark)); // This site, inside another one.
  const blank = document.body.appendChild(document.createElement("iframe"));
  gated(blank.contentWindow, "blank");
  if (engine) return; // The rest is about cozzle's script.
  frame(at(other, "/ask?name=names&names"));
  ask(window, "odd", Object.assign(document.all, { publicKey: key() }));
  let reads = 0; // Each option is read once.
  const twice = { get publicKey() { return reads++ ? { challenge: new Uint8Array(16), timeout: 1 } : undefined; } };
  navigator.credentials.get(twice).catch(() => {});
  setTimeout(() => postMessage({ name: "once", answer: reads === 1 ? "refused" : "read " + reads + " times" }), 500);
};
</script><body><h1>Passkeys</h1></body>"""


class Handler(http.server.BaseHTTPRequestHandler):
    def do_GET(self):
        path = self.path.split("?")[0]
        kind, extra, status = "text/html; charset=utf-8", [], 200
        if path == "/":
            body = INDEX.replace("OTHER", OTHER)
            extra = [("Set-Cookie", "secret=2; HttpOnly; Path=/")]
        elif path == "/second":
            body = "<!doctype html><title>Second</title><h1>Second page</h1>"
        elif path == "/hostile":
            body = (pathlib.Path(__file__).parent.parent / "page-tools/hostile.html").read_text(encoding="utf-8")
        elif path == "/frame":
            body = FRAME
        elif path == "/passkeys":
            body = PASSKEYS
        elif path == "/ask":
            body = ASK
        elif path == "/names":
            body = "<!doctype html><title>Names</title>" + "".join(
                f'<a id="{name}"></a>' for name in ("__cozzleAgent", "cozzlePage", "webkit", "ipc", "addEventListener"))
        elif path == "/popup":
            body = POPUP.replace("SITE", f"http://localhost:{OTHER}")
        elif path == "/idp":
            body = IDP
        elif path == "/child":
            body = CHILD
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

    def do_POST(self):
        self.rfile.read(int(self.headers.get("Content-Length") or 0))
        self.do_GET()

    def log_message(self, *args):
        pass


PORT, OTHER = int(sys.argv[1]), sys.argv[2]
http.server.ThreadingHTTPServer(("127.0.0.1", PORT), Handler).serve_forever()
