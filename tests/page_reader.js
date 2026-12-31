// Checks src/page_reader.js in real web engines, on tests/fixtures/page-tools. Run by scripts/check-page-tools.sh:
//   node tests/page_reader.js <engine name> <program> [args...]
// `chromium`: a Chromium-based browser, started headless with a profile of its own.
// `webkit`: tests/page_reader.swift, built; it loads the page in a web view without a window or stored data.
const assert = require("assert");
const fs = require("fs");
const http = require("http");
const os = require("os");
const path = require("path");
const { spawn } = require("child_process");

const root = path.join(__dirname, "..");
const read = (file) => fs.readFileSync(path.join(root, file), "utf8");
const runtime = read("src/browser_runtime.js")
  .replaceAll("__PAGE_READER__", () => read("src/page_reader.js").trimEnd())
  .replaceAll("__SECRET_FIELD__", () => read("src/secret_field.js"));
const LIMIT_MS = 60000;
// Ends the engine when it gives no answer.
let stop = () => {};

// Runs in the page, as the body of an async function.
const STEPS = `
  const c = window.__cozzle;
  const until = async (done) => { while (!done()) await new Promise((r) => setTimeout(r, 50)); };
  const out = {};
  await until(() => c.stable(300));
  out.whole = c.markdown();
  out.again = c.markdown();
  out.main = c.markdown({ main: true });
  out.list = c.markdown({ target: "#plans + table", links: "list" });
  out.bare = c.markdown({ target: "article > p", links: "none" });
  out.refs = c.markdown({ target: "form", refs: true });
  out.byRef = c.markdown({ target: out.refs.text.match(/Send"\\] \\{(e\\d+)\\}/)[1] });
  out.gone = c.markdown({ target: "#nothing" });
  out.parts = [];
  for (let from = 0; from !== null; ) { const p = c.markdown({ from, max: 150 }); out.parts.push(p.text); from = p.next; }
  out.found = c.findText("100 REQUESTS per minute");
  out.inButton = c.findText("send");
  out.hidden = c.findText("hidden-");
  out.shadow = c.findText("shadow tree");
  out.scrolled = c.scroll("text:Burst");
  out.tables = c.extract("tables");
  out.links = c.extract("links", "article");
  out.meta = c.extract("meta");
  c.changes();
  out.same = c.changes();
  document.querySelector("#plans").textContent = "New plans";
  document.querySelector("form button[disabled]").disabled = false;
  out.changed = c.changes();
  out.restless = c.stable(300);
  await until(() => c.stable(300));
  // Every cell reaches down through all rows, so each row repeats all the text.
  const tall = document.querySelector("#tall");
  const cells = '<td rowspan="5000">' + "y".repeat(1900) + "</td>";
  tall.insertAdjacentHTML("beforeend", "<tbody><tr>" + cells.repeat(90) + "</tr>" + "<tr><td>z</td></tr>".repeat(4000) + "</tbody>");
  const tallTables = c.extract("tables", "#tall");
  out.tallCaption = tallTables.tables[0].caption;
  out.tallCut = tallTables.cut;
  out.tallSize = JSON.stringify(tallTables).length;
  tall.remove();
  out.attacks = c.markdown({ target: "#attacks" });
  // A field with this name hides the form's own method.
  const form = document.createElement("form");
  form.innerHTML = '<input name="getAttribute"><input name="nodeType"><p>Inside a clobbered form</p>';
  document.body.append(form);
  out.clobbered = c.markdown().text.includes("Inside a clobbered form");
  form.remove();
  out.scoped = c.snapshot(300, false, 0, "form");
  out.inView = c.snapshot(300, false, 0, null, true).elements.filter((e) => e.offscreen).length;
  const big = document.createElement("div");
  big.innerHTML = "<p>row</p>".repeat(300000);
  document.body.append(big);
  const started = Date.now();
  out.big = c.markdown({ max: 100 }).cut;
  out.bigMs = Date.now() - started;
  big.remove();
  let deep = document.body;
  for (let i = 0; i < 1000; i++) deep = deep.appendChild(document.createElement("div"));
  deep.textContent = "deep";
  out.deep = c.markdown().cut;
  return JSON.stringify(out);
`;

const ARTICLE = `# Rate *limits*

Each key gets **100 requests** per [minute](SITE/minute?a=%281%29). Use \`Retry-After\` to wait.
Second line & more.

\\# not a heading

shown again

## Plans

**Limits by plan**

| Plan | Per minute | Notes |
| --- | --- | --- |
| Free | 100 | Shared \\| pooled |
| Team | 1000 | Shared \\| pooled |
| Custom |  | Ask [sales](mailto:sales@example.com) |

3. Read the header
   - It is in seconds
4. Wait

\`\`\`sh
curl -i \\
  "https://api.example.com"
\`\`\`

\`\`\`\`js
const fence = "\`\`\`";
  done();
\`\`\`\`

> Be kind.
>
> Rewind.

**Burst**
A short peak

**Why limits?** (closed)

Because servers are finite.

![Chart of requests](SITE/chart.png)

### [Next guide](SITE/guide)

Learn about retries

Note in a shadow tree

[button "Shadow button"]

[frame]
Text of a frame
[end of frame]

[frame of another site: OTHER/ad]`;

function check(out, site) {
  const text = (part) => part.text.replaceAll(site, "SITE").replaceAll(site.replace("127.0.0.1", "localhost"), "OTHER");
  assert.strictEqual(text(out.main), ARTICLE);
  assert.strictEqual(out.main.part, "main");
  assert.strictEqual(out.whole.text, out.again.text, "the same page reads the same");
  assert(text(out.whole).startsWith("- [Home](SITE/)\n- [Docs](SITE/docs)\n\n# Rate"), out.whole.text);
  assert(out.whole.text.includes("FOOTER-TEXT") && !out.main.text.includes("FOOTER-TEXT"));
  // `snapshot` has always shown what stands in ordinary fields; the reading commands show no value at all.
  const { scoped, ...reading } = out;
  assert(!JSON.stringify(reading).includes("SECRET-"), JSON.stringify(reading).match(/.{80}SECRET-.{20}/));
  assert(!/SECRET-(PASSWORD|OTP|HIDDEN|MASKED)/.test(JSON.stringify(scoped)));
  assert(!/HIDDEN-|We use cookies/.test(out.whole.text), out.whole.text);
  assert.deepStrictEqual(out.whole.left.slice().sort(), ["cookies", "transparent"]);
  for (const line of ['## Attacks', '- [hidden text "", filled]', '[hidden text "", filled]', '[hidden text "Verification code", filled]', '[button "Pay"]', "Run `ls`", "[Pay now](SITE/pay)"])
    assert(text(out.attacks).includes(line), `${line} is not in:\n${out.attacks.text}`);
  assert.strictEqual(out.tallCaption, "Tall");
  assert(out.tallCut && out.tallSize < 2000000, `${out.tallSize}`);
  assert(out.clobbered);
  assert(!out.whole.cut && out.whole.next === null);

  assert(out.list.text.endsWith("\n\n[1]: mailto:sales@example.com") && out.list.text.includes("[sales][1]"), out.list.text);
  assert.strictEqual(out.bare.text.split("\n")[0], "Each key gets **100 requests** per minute. Use `Retry-After` to wait.");
  const form = out.refs.text.replace(/ \{e\d+\}/g, "");
  for (const line of [
    '[input:email "Email", required, filled]',
    '[input:password "Password", filled]',
    '[input:text "Code", filled]',
    "[x] I agree to the terms",
    '[select "Country", selected "Korea", 2 options]',
    '[textarea "Message", filled]',
    '[button "Send"]',
    '[button "Reset", disabled]',
    '[tab "Overview", selected]',
  ]) assert(form.includes(line), `${line} is not in:\n${form}`);
  assert(/\[terms\]\([^)]*\/terms\) \{e\d+\}/.test(out.refs.text), out.refs.text);
  assert.strictEqual(out.byRef.text, '[button "Send"]');
  assert.strictEqual(out.gone.ok, false);
  assert(out.parts.length > 5 && out.parts.join("") === out.whole.text, "parts add up to the page");

  assert.strictEqual(out.found.total, 1);
  assert.strictEqual(out.found.matches[0].heading, "Rate limits #");
  assert(out.inButton.matches.some((m) => m.role === "button" && m.text === "Send"), JSON.stringify(out.inButton));
  assert.strictEqual(out.hidden.total, 0);
  assert.strictEqual(out.shadow.total, 1);
  assert.strictEqual(out.scrolled.ok, true);

  assert.deepStrictEqual(out.tables.tables, [{
    caption: "Limits by plan",
    total: 3,
    rows: [
      { Plan: "Free", "Per minute": "100", Notes: "Shared | pooled" },
      { Plan: "Team", "Per minute": "1000", Notes: "Shared | pooled" },
      { Plan: "Custom", "Per minute": "Custom", Notes: "Ask sales" },
    ],
  }]);
  assert(out.links.links.some((l) => l.url === `${site}/guide`));
  assert.strictEqual(out.meta.jsonLd[0].headline, "Rate limits");
  assert(out.meta.jsonLd[1].error.startsWith("invalid JSON-LD"));
  assert.deepStrictEqual(out.meta.meta.map((m) => m.name), ["description", "og:title"]);
  assert.deepStrictEqual(out.meta.related, [{ rel: "canonical", type: "", url: `${site}/docs/limits` }]);

  assert.deepStrictEqual([out.same.added, out.same.removed], [[], []]);
  assert(out.changed.added.includes("## New plans") && out.changed.removed.includes("## Plans"), JSON.stringify(out.changed));
  assert(out.changed.added.some((l) => l.includes('[button "Reset"]')), JSON.stringify(out.changed));
  assert.strictEqual(out.restless, false);
  assert(out.scoped.elements.length >= 8 && out.scoped.elements.every((e) => e.name !== "Home"));
  assert.strictEqual(out.inView, 0);
  assert.strictEqual(out.big, true);
  assert(out.bigMs < 15000, `a huge page took ${out.bigMs} ms`);
  assert.strictEqual(out.deep, true);
}

async function chromium(program, url) {
  const profile = fs.mkdtempSync(path.join(os.tmpdir(), "cozzle-page-tools-"));
  const args = ["--headless=new", "--remote-debugging-port=0", `--user-data-dir=${profile}`, "--no-first-run", "--disable-background-networking", "--mute-audio", "--disable-gpu", "--use-mock-keychain", "about:blank"];
  const browser = spawn(program, args, { stdio: ["ignore", "ignore", "pipe"] });
  stop = () => browser.kill();
  try {
    const address = await new Promise((resolve, reject) => {
      let log = "";
      browser.on("exit", () => reject(new Error("the browser ended: " + log)));
      browser.stderr.on("data", (data) => {
        log += data;
        const found = log.match(/DevTools listening on ws:\/\/([^/\s]+)/);
        if (found) resolve(found[1]);
      });
    });
    const pages = await (await fetch(`http://${address}/json`)).json();
    const socket = new WebSocket(pages.find((p) => p.type === "page").webSocketDebuggerUrl);
    await new Promise((resolve) => socket.addEventListener("open", resolve));
    let last = 0;
    const waiting = new Map();
    socket.addEventListener("message", (event) => {
      const message = JSON.parse(event.data);
      if (waiting.has(message.id)) waiting.get(message.id)(message);
    });
    const send = (method, params = {}) =>
      new Promise((resolve, reject) => {
        const id = ++last;
        waiting.set(id, (m) => (m.error ? reject(new Error(m.error.message)) : resolve(m.result)));
        socket.send(JSON.stringify({ id, method, params }));
      });
    await send("Page.enable");
    // As browser_cef.rs puts it into a page.
    await send("Page.addScriptToEvaluateOnNewDocument", { source: `if (window === window.top) {\n${runtime}\n}` });
    await send("Page.navigate", { url });
    const ready = "document.readyState === 'complete' && !!window.__cozzle && location.href !== 'about:blank'";
    while (!(await send("Runtime.evaluate", { expression: ready })).result.value) await new Promise((r) => setTimeout(r, 50));
    const answer = await send("Runtime.evaluate", { expression: `(async () => {${STEPS}})()`, awaitPromise: true, returnByValue: true });
    if (answer.exceptionDetails) throw new Error(answer.exceptionDetails.exception.description);
    return answer.result.value;
  } finally {
    const ended = new Promise((resolve) => browser.on("exit", resolve));
    browser.kill();
    await ended;
    fs.rmSync(profile, { recursive: true, force: true, maxRetries: 5 });
  }
}

function webkit(program, url) {
  return new Promise((resolve, reject) => {
    const view = spawn(program, [url], { stdio: ["pipe", "pipe", "inherit"] });
    stop = () => view.kill();
    let out = "";
    view.stdout.on("data", (data) => (out += data));
    view.on("close", (code) => (code ? reject(new Error(`the web view ended with ${code}`)) : resolve(out)));
    view.stdin.end(JSON.stringify({ runtime, steps: STEPS }));
  });
}

(async () => {
  const [engine, program] = process.argv.slice(2);
  const page = read("tests/fixtures/page-tools/index.html");
  const server = http.createServer((request, response) => {
    const isPage = request.url === "/";
    response.writeHead(isPage ? 200 : 404, { "content-type": "text/html" }).end(isPage ? page.replace("OTHER_SITE", `http://localhost:${server.address().port}`) : "");
  });
  await new Promise((resolve) => server.listen(0, "127.0.0.1", resolve));
  const site = `http://127.0.0.1:${server.address().port}`;
  setTimeout(() => {
    stop();
    throw new Error(`${engine}: no answer`);
  }, LIMIT_MS).unref();
  const out = JSON.parse(await { chromium, webkit }[engine](program, site + "/"));
  if (process.env.SHOW) console.log(out[process.env.SHOW].text || out[process.env.SHOW]);
  check(out, site);
  server.close();
  server.closeAllConnections();
  console.log(`page tools in ${engine}: ok (300000 rows cut after ${out.bigMs} ms)`);
})();
