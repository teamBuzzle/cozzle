#!/usr/bin/env python3
"""Check that the keys of cozzle's request card still answer the prompts of a Claude Code version.

    python3 scripts/check-claude-keys.py [path to claude]

Runs it in a pseudo-terminal with an empty home and settings folder in a temporary folder. A stand-in for the
API on localhost makes it ask; there is no sign-in and no call to a model. macOS and Linux. Raise the version
in tests/fixtures/agents/tested-versions.toml only when every line says ok. The keys mirror `keys`, the
hints `held_by_draft` and the plan options `plan_keys` in src/agent_ask.rs.
"""

import fcntl
import http.server
import json
import os
import pty
import re
import select
import shutil
import signal
import struct
import sys
import tempfile
import termios
import threading
import time

KEY_GAP = 0.15
SETTLED = 0.7  # The card takes no answer sooner (`TOP_FOR` in src/asks.rs).
HINTS = ["Send or clear your message", "It shows once you send or clear"]
MOMENT = "You can answer in a moment"  # The hint after the message is gone.


def question(text, multi, *labels):
    options = [{"label": label, "description": f"About {label}"} for label in labels]
    return {"question": text, "header": "Pick", "multiSelect": multi, "options": options}


COLOR = question("Which color?", False, "Red", "Green", "Blue")
FRUIT = question("Which fruits?", True, "Apple", "Banana", "Cherry")
BASH = ("Bash", {"command": "touch made.txt", "description": "Make a file"})
PLAN = ("ExitPlanMode", {})


def ask(*questions):
    return ("AskUserQuestion", {"questions": list(questions)})


# Name, tool call, keys, what the next request to the API must hold (None: the turn ends without one).
CASES = [
    ("allow", BASH, ["1"], "no output"),
    ("allow for session", BASH, ["2"], "no output"),
    ("deny", BASH, ["\x1b"], None),
    ("plan: deny", PLAN, ["\x1b"], None),
    ("question", ask(COLOR), ["2"], '"Which color?"="Green"'),
    ("question: deny", ask(COLOR), ["\x1b"], None),
    ("multiple choice", ask(FRUIT), ["1", "3", "\t", "\r"], '"Which fruits?"="Apple, Cherry"'),
    ("two questions", ask(COLOR, FRUIT), ["3", "2", "\t", "\r"], '"Which color?"="Blue", "Which fruits?"="Banana"'),
]


# Settings, the mode before plan mode, key, its option in the words of `plan_keys`, the mode after it.
AUTO, CONFIRM = "Yes, and use auto mode", "Yes, manually approve edits"
BYPASS = "Yes, and switch to BYPASS PERMISSIONS (no further prompts) for this session"
CLEAR = {"showClearContextOnPlanAccept": True}
NO_AUTO = {"permissions": {"disableAutoMode": "disable"}}
PLANS = [
    *(({}, mode, "1", AUTO, "auto mode on") for mode in ("default", "acceptEdits", "plan")),
    ({}, "bypassPermissions", "1", BYPASS, "bypass permissions on"),
    (NO_AUTO, "default", "1", "Yes, auto-accept edits", "accept edits on"),
    *(({}, mode, "2", CONFIRM, "manual mode on") for mode in ("default", "acceptEdits", "plan", "bypassPermissions")),
    (CLEAR, "default", "2", AUTO, "auto mode on"),
    (CLEAR, "default", "3", CONFIRM, "manual mode on"),
]


class Api(http.server.BaseHTTPRequestHandler):
    """Calls the tool of the case once, then says ok. Keeps the results the agent sends back."""

    protocol_version = "HTTP/1.1"

    def log_message(self, *_):
        pass

    def send(self, kind, body):
        self.send_response(200)
        self.send_header("content-type", kind)
        self.send_header("content-length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def do_HEAD(self):
        self.send("application/json", b"")

    def do_GET(self):
        self.send("application/json", b"{}")

    def do_POST(self):
        body = json.loads(self.rfile.read(int(self.headers.get("content-length") or 0)) or b"{}")
        if "messages" not in body or "count_tokens" in self.path:
            return self.send("application/json", b'{"input_tokens":1}')
        run = self.server.run
        block = {"type": "text", "text": "ok"}
        if any(tool.get("name") == "Bash" for tool in body.get("tools") or []):
            time.sleep(run.think)
            for message in body["messages"]:
                for part in message["content"] if isinstance(message["content"], list) else []:
                    if part.get("type") == "tool_result":
                        run.results[part["tool_use_id"]] = json.dumps(part["content"], ensure_ascii=False)
            if run.calls:
                name, tool_input = run.calls.pop(0)
                if name == "Write":  # The plan goes into the file Claude Code names.
                    path = re.search(r'/[^\s"\\`]+/plans/[^\s"\\`]+\.md', json.dumps(body))
                    tool_input = {"file_path": path.group(0) if path else "plan.md", "content": "1. Change a file.\n"}
                block = {"type": "tool_use", "id": f"toolu_{name}", "name": name, "input": tool_input}
        stop = "tool_use" if block["type"] == "tool_use" else "end_turn"
        message = {"id": "msg_1", "type": "message", "role": "assistant", "model": body.get("model"), "content": [],
                   "stop_reason": None, "stop_sequence": None, "usage": {"input_tokens": 1, "output_tokens": 1}}
        if not body.get("stream"):
            return self.send("application/json", json.dumps({**message, "content": [block], "stop_reason": stop}).encode())
        if stop == "tool_use":
            start = {**block, "input": {}}
            delta = {"type": "input_json_delta", "partial_json": json.dumps(block["input"])}
        else:
            start, delta = {"type": "text", "text": ""}, {"type": "text_delta", "text": block["text"]}
        events = [
            {"type": "message_start", "message": message},
            {"type": "content_block_start", "index": 0, "content_block": start},
            {"type": "content_block_delta", "index": 0, "delta": delta},
            {"type": "content_block_stop", "index": 0},
            {"type": "message_delta", "delta": {"stop_reason": stop, "stop_sequence": None}, "usage": {"output_tokens": 1}},
            {"type": "message_stop"},
        ]
        self.send("text/event-stream", "".join(f"event: {e['type']}\ndata: {json.dumps(e)}\n\n" for e in events).encode())


class Run:
    def __init__(self, claude, call, think=0.2, mode=None, settings=None):
        self.calls = [("Write", {}), call] if call == PLAN else [call]
        self.tool, self.think, self.results, self.out, self.state = call[0], think, {}, b"", ""
        self.root = os.path.realpath(tempfile.mkdtemp(prefix="cozzle-claude-keys-"))
        home, config, work = (os.path.join(self.root, name) for name in ("home", "config", "work"))
        for folder in (home, config, work):
            os.mkdir(folder)
        trusted = {work: {"hasTrustDialogAccepted": True, "hasCompletedProjectOnboarding": True}}
        with open(os.path.join(config, ".claude.json"), "w") as f:
            json.dump({"hasCompletedOnboarding": True, "theme": "dark", "projects": trusted}, f)
        with open(os.path.join(config, "settings.json"), "w") as f:
            json.dump({"skipDangerousModePermissionPrompt": True, **(settings or {})}, f)
        self.api = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Api)
        self.api.daemon_threads, self.api.run = True, self
        threading.Thread(target=self.api.serve_forever, daemon=True).start()
        env = {
            "HOME": home, "CLAUDE_CONFIG_DIR": config, "PATH": "/usr/bin:/bin", "SHELL": "/bin/bash", "LANG": "en_US.UTF-8",
            "TERM": "xterm-256color", "TERM_PROGRAM": "ghostty", "ANTHROPIC_AUTH_TOKEN": "stand-in",
            "ANTHROPIC_BASE_URL": f"http://127.0.0.1:{self.api.server_port}",
            "CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC": "1", "DISABLE_AUTOUPDATER": "1", "DISABLE_TELEMETRY": "1",
        }
        self.pid, self.fd = pty.fork()
        if self.pid == 0:
            fcntl.ioctl(0, termios.TIOCSWINSZ, struct.pack("HHHH", 45, 110, 0, 0))
            os.chdir(work)
            os.execve(claude, [claude, "--permission-mode", mode or ("plan" if call == PLAN else "default")], env)

    def wait(self, seconds, until=lambda: False):
        end = time.monotonic() + seconds
        while time.monotonic() < end and not until():
            if not select.select([self.fd], [], [], 0.05)[0]:
                continue
            try:
                data = os.read(self.fd, 65536)
            except OSError:
                break
            self.out += data
            if b"\x1b]7501;?" in data:
                os.write(self.fd, b"\x1b]7501;?\x07")
            for state in re.findall(rb"\x1b\]7501;state=(\w+)(?![^\x07\x1b]*:id=)", data):
                self.state = state.decode()
        return until()

    def press(self, *keys):
        for key in keys:
            os.write(self.fd, key.encode())
            self.wait(KEY_GAP)

    def ask(self, in_plan_mode=False):
        if not self.wait(30, lambda: self.state == "idle"):
            return False
        self.wait(1)
        for _ in range(6):  # Shift+Tab goes through the modes.
            if not in_plan_mode or self.shows("plan mode on"):
                break
            self.press("\x1b[Z")
            self.wait(0.5)
        self.press("go")
        self.wait(0.3)
        self.press("\r")
        return True

    def shows(self, text, since=0):
        """Whether the output from byte `since` on holds the text, whatever moves the cursor between its words."""
        out = self.out[since:]
        plain = re.sub(rb"\x1b\][^\x07\x1b]*(\x07|\x1b\\)|\x1b\[[0-9;:<=>?]*[ -/]*[@-~]", b"", out).decode(errors="replace")
        return "".join(text.split()) in "".join(plain.split())

    def close(self):
        os.kill(self.pid, signal.SIGTERM)
        for _ in range(50):
            if os.waitpid(self.pid, os.WNOHANG)[0]:
                break
            self.wait(0.1)
        else:
            os.kill(self.pid, signal.SIGKILL)
            os.waitpid(self.pid, 0)
        os.close(self.fd)
        self.api.shutdown()
        shutil.rmtree(self.root, ignore_errors=True)


def check(claude, call, keys, expected):
    run = Run(claude, call)
    try:
        if not run.ask() or not run.wait(20, lambda: run.state == "blocked"):
            return "no prompt came up"
        run.wait(SETTLED)
        run.press(*keys)
        run.wait(5, lambda: run.state in ("done", "idle"))
        result = run.results.get(f"toolu_{run.tool}")
        if expected is None:
            return None if result is None and run.state == "idle" else f"not denied: {run.state} {result}"
        got = (result or "").replace('\\"', '"')
        return None if expected in got else f"{run.state}, the tool got {result}"
    finally:
        run.close()


def check_plan(claude, settings, mode, key, option, after):
    """The option of the plan approval has this number and these words, and leads to this mode."""
    run = Run(claude, PLAN, mode=mode, settings=settings)
    try:
        if not run.ask(in_plan_mode=True) or not run.wait(20, lambda: run.state == "blocked"):
            return "no prompt came up"
        run.wait(SETTLED)
        if not run.shows("proceed? ❯ 1.") or not run.shows(f"{key}. {option}"):
            return f"no option '{key}. {option}'"
        pressed = len(run.out)
        run.press(key)
        run.wait(20, lambda: run.state in ("done", "idle"))
        run.wait(1)
        # Only the letters that differ may have been drawn. Another size draws the whole line.
        fcntl.ioctl(run.fd, termios.TIOCSWINSZ, struct.pack("HHHH", 44, 100, 0, 0))
        run.wait(5, lambda: run.shows(after, pressed))
        if "approved your plan" not in run.results.get("toolu_ExitPlanMode", ""):
            return f"not approved: {run.state} {run.results.get('toolu_ExitPlanMode')}"
        return None if run.shows(after, pressed) else f"not in '{after}' after it"
    finally:
        run.close()


def check_draft(claude, call):
    """A prompt behind an unsent message must say so in the words cozzle knows."""
    run = Run(claude, call, think=2)
    try:
        if not run.ask():
            return "did not start"
        run.wait(0.5)
        run.press("my draft")
        if not run.wait(20, lambda: run.state == "blocked"):
            return "no prompt came up"
        run.wait(2)
        return None if any(run.shows(hint) for hint in HINTS) else "none of the known hints is on the screen"
    finally:
        run.close()


def check_moment(claude, call, key):
    """Right after Ctrl+S put the unsent message aside, the prompt takes the key or says that it does not yet."""
    run = Run(claude, call, think=2)
    try:
        if not run.ask():
            return "did not start"
        run.wait(0.5)
        run.press("my draft")
        if not run.wait(20, lambda: run.state == "blocked"):
            return "no prompt came up"
        run.wait(1.5)
        pressed = len(run.out)
        run.press("\x13", key)
        run.wait(8, lambda: bool(run.results) or run.shows(MOMENT, pressed))
        return None if run.results or run.shows(MOMENT, pressed) else f"it took no key and did not say '{MOMENT}'"
    finally:
        run.close()


def main():
    claude = sys.argv[1] if len(sys.argv) > 1 else shutil.which("claude")
    if not claude:
        sys.exit("No claude found. Give its path.")
    claude = os.path.realpath(claude)
    checks = [(name, lambda c=call, k=keys, e=expected: check(claude, c, k, e)) for name, call, keys, expected in CASES]
    for settings, mode, key, option, after in PLANS:
        name = f"plan from {mode}{' with ' + ' '.join(settings) if settings else ''}: {key}. {option}"
        checks.append((name, lambda p=(settings, mode, key, option, after): check_plan(claude, *p)))
    checks += [(f"unsent message: {call[0]}", lambda c=call: check_draft(claude, c)) for call in (BASH, PLAN, ask(COLOR))]
    for call, key in ((BASH, "1"), (ask(COLOR), "2")):
        checks.append((f"right after Ctrl+S: {call[0]}", lambda c=call, k=key: check_moment(claude, c, k)))
    failed = 0
    for name, run in checks:
        problem = run()
        failed += problem is not None
        print(f"{'ok  ' if problem is None else 'FAIL'} {name}{'' if problem is None else ': ' + problem}", flush=True)
    sys.exit(1 if failed else 0)


if __name__ == "__main__":
    main()
