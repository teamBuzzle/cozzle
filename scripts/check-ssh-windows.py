"""Checks saved SSH and browser logins on Windows: drives a debug cozzle and its CLI against a local
OpenSSH server and a local HTTPS site.

Run by .github/workflows/ssh-windows.yml, which sets up the server and an account for it. Standard input
has the account's password, the first argument names the site's certificate and key (one PEM file). Needs
target/debug/cozzle.exe and cozzle-cli.exe. The app runs with a home, vault, known-hosts file and SSH config
of its own. Passwords are made by the job and never printed.
"""

import base64
import ctypes
import hashlib
import hmac
import http.server
import json
import os
import re
import secrets
import shutil
import ssl
import stat
import struct
import subprocess
import sys
import tempfile
import threading
import time
import urllib.parse
from ctypes import wintypes

# It changes the server's keys and ends every cozzle-cli of the machine.
if os.environ.get("GITHUB_ACTIONS") != "true":
    sys.exit("check-ssh-windows: only for a throwaway CI machine")

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
BIN = os.path.join(ROOT, "target", "debug")
SSH = os.path.join(os.environ["SystemRoot"], "System32", "OpenSSH")
ETC = os.path.join(os.environ["ProgramData"], "ssh")
USER, PORT = "cozzletest", "2222"
PASSWORD = sys.stdin.readline().strip()
WRONG, PASSPHRASE, MASTER, SITE = ("aA1!" + secrets.token_hex(12) for _ in range(4))
TOTP = base64.b32encode(secrets.token_bytes(20)).decode()
SECRETS = (PASSWORD, WRONG, PASSPHRASE, MASTER, SITE, TOTP)

# Below the profile, which only this user can open.
tmp = tempfile.mkdtemp(prefix="cz", dir=os.path.join(os.environ["LOCALAPPDATA"], "Temp"))
P = lambda *a: os.path.join(tmp, *a)
fails, leaks, app, me = [], [], None, ""  # me: which cozzle the functions below talk to
counter = iter(range(1, 10**6))
moved = {}  # variables that `korean_folder` gives the app and its CLI another value


def hide(text):
    for secret in SECRETS:
        text = text.replace(secret, "(removed)")
    return text


def say(*words):
    sys.stdout.reconfigure(encoding="utf8", errors="replace")
    print(hide(" ".join(str(w) for w in words)), flush=True)


def run(*args, **kw):
    return subprocess.run(args, capture_output=True, text=True, errors="replace", **kw)


def until(f, what, secs=60):
    end = time.time() + secs
    while time.time() < end:
        value = f()
        if value:
            return value
        time.sleep(0.3)
    raise AssertionError("timeout: " + what)


# ---- the server


def server_log():
    try:
        with open(os.path.join(ETC, "logs", "sshd.log"), errors="replace") as f:
            return f.read()
    except FileNotFoundError:
        return ""


def count(text):
    return server_log().count(text)


def host_key(name):
    "Restarts the server with the host key `name`."
    path = os.path.join(ETC, "sshd_config")
    with open(path) as f:
        text = f.read()
    with open(path, "w") as f:
        f.write(re.sub(r"(?m)^HostKey .*$", f"HostKey __PROGRAMDATA__/ssh/{name}", text))
    for _ in range(5):
        done = run("powershell", "-NoProfile", "-Command", "Restart-Service sshd -Force -ErrorAction Stop")
        if done.returncode == 0:
            return
        time.sleep(3)
    test = run(os.path.join(SSH, "sshd.exe"), "-t")
    events = run("powershell", "-NoProfile", "-Command",
                 "Get-WinEvent -MaxEvents 8 -LogName OpenSSH/Operational | Format-List TimeCreated, Message;"
                 "Get-WinEvent -MaxEvents 4 -FilterHashtable @{LogName='System'; ProviderName='Service Control Manager'}"
                 " | Format-List TimeCreated, Message; Get-Acl $env:ProgramData/ssh/* | Format-List Path, Owner, AccessToString")
    raise AssertionError("\n".join(("sshd does not start", done.stderr, test.stdout, test.stderr, events.stdout)))


# ---- the app


def setup():
    for folder in ("local", "roaming", "ws/demo-app"):
        os.makedirs(P(folder))
    with open(P("sshconfig"), "w") as f:
        f.write(f'Host *\n  UserKnownHostsFile "{P("kh")}"\n  GlobalKnownHostsFile none\n  IdentityFile "{P("none")}"\n')
    with open(P("master"), "w") as f:
        f.write(MASTER)
    make_home()
    made = run(os.path.join(SSH, "ssh-keygen.exe"), "-q", "-t", "ed25519", "-N", PASSPHRASE, "-C", "test", "-f", P("key"))
    assert made.returncode == 0, made.stderr
    made = run(os.path.join(SSH, "ssh-keygen.exe"), "-q", "-t", "ed25519", "-N", "", "-C", "open", "-f", P("open-key"))
    assert made.returncode == 0, made.stderr
    with open(os.path.join(ETC, "cozzle_keys"), "w") as keys:
        for name in ("key.pub", "open-key.pub"):
            with open(P(name)) as f:
                keys.write(f.read())


def make_home():
    "The home and settings of the cozzle `me`."
    os.makedirs(P(f"home{me}/.config/cozzle"))
    os.makedirs(P("run" + me))
    env, script = P("env" + me), P(f"env{me}.cmd")
    with open(script, "w") as f:
        # Only the first terminal tells where the app listens.
        f.write(f'@if not exist "{env}" (set COZZLE> "{env}.tmp" & move "{env}.tmp" "{env}" >nul)\n')
    settings = {"systemNotifications": False, "language": "en", "browser": {"agentLoginConfirm": False},
                "terminalShell": os.environ["ComSpec"], "terminalShellArgs": f"/d /k {script}"}
    with open(P(f"home{me}/.config/cozzle/settings.json"), "w") as f:
        json.dump(settings, f)


def base_env():
    env = {k: v for k, v in os.environ.items() if not k.startswith(("COZZLE_", "SSH_"))}
    env.update(HOME=P("home" + me), USERPROFILE=P("home" + me), LOCALAPPDATA=P("local"), APPDATA=P("roaming"),
               XDG_RUNTIME_DIR=P("run" + me), COZZLE_TEST_INPUT=P("input" + me), COZZLE_SSH_CONFIG=P("sshconfig"),
               COZZLE_UPDATE_URL="http://127.0.0.1:1/none", RUST_BACKTRACE="1")
    env.update(moved)
    return env


def start_app(*folder):
    global app, cli_env
    if os.path.exists(P("env" + me)):
        os.remove(P("env" + me))
    open(P("input" + me), "w").close()
    with open(P(f"app-{next(counter):04}.log"), "w") as log:
        app = subprocess.Popen([os.path.join(BIN, "cozzle.exe"), *folder], env=base_env(), stdout=log, stderr=log)
    until(lambda: os.path.exists(P("env" + me)) or app.poll() is not None, "the app's address", 120)
    assert app.poll() is None, f"the app ended with {app.returncode}"
    cli_env = base_env()
    with open(P("env" + me), errors="replace") as f:
        cli_env.update(line.rstrip("\n").split("=", 1) for line in f if "=" in line)


def app_log():
    "What every app of this run said, oldest first."
    text = ""
    for name in sorted(n for n in os.listdir(tmp) if n.startswith("app-")):
        with open(P(name), errors="replace") as f:
            text += f"-- {name}\n" + f.read()
    return text


def send(*lines):
    with open(P("input" + me), "a") as f:
        f.write("".join(line + "\n" for line in lines))


def dump(kind="dump"):
    path = P(f"dump-{next(counter)}.json")
    send("draw", "wait 60", "draw", f"{kind} {path}")

    def ready():
        try:
            with open(path, encoding="utf8") as f:
                return [json.load(f)]  # in a list: an empty answer is an answer
        except (OSError, ValueError):
            return None

    return until(ready, kind)[0]


def cli(*args, stdin=None, wait=True):
    process = subprocess.Popen([os.path.join(BIN, "cozzle-cli.exe"), *args], env=cli_env, stdin=subprocess.PIPE,
                               stdout=subprocess.PIPE, stderr=subprocess.STDOUT, encoding="utf8", errors="replace")
    process.stdin.write(stdin or "")
    process.stdin.close()
    process.stdin = None
    return process.communicate(timeout=120)[0] if wait else process


def button(choice):
    return next((c for c in dump()["asks"]["corner"] if c["name"] == "ask-" + choice), None)


def pending():
    return {ask["seq"] for ask in dump()["asks"]["pending"]}


def card_title():
    "The title of the approval card in view: of all that wait, the oldest."
    return next((ask["tool"] for ask in dump()["asks"]["pending"] if ask["card"]), "")


def card(choice, expect):
    "Answers the approval card, which must say `expect`."
    until(lambda: button(choice), "card " + expect)
    # Another card on top would get the click.
    title = card_title()
    assert expect in title, (expect, title)
    before = pending()
    at = button(choice)
    x, y = int(at["x"] + at["w"] / 2), int(at["y"] + at["h"] / 2)
    # A new card takes no click at first.
    send("wait 800", f"move {x} {y}", "wait 50", f"down {x} {y}", f"up {x} {y}", "wait 300")
    if expect:
        until(lambda: before - pending(), "card closes")


def read(tab):
    return cli("tab", "read", str(tab))


def add(name, host, *extra, secret):
    process = cli("ssh", "add", "--name", name, "--host", host, "--port", PORT, "--user", USER, *extra,
                  "--password-stdin", stdin=secret, wait=False)
    card("allow", "add the SSH login " + name)
    out = process.communicate(timeout=120)[0]
    assert process.returncode == 0, out


def open_login(name, *extra, trust=False):
    process = cli("ssh", "open", name, *extra, wait=False)
    card("allow", "use the SSH login " + name)
    out = process.communicate(timeout=120)[0]
    assert process.returncode == 0, out
    if trust:
        card("allow", "Trust the key of")
    return int(re.search(r'"?id"?\s*[:=]\s*(\d+)', out).group(1))


def allowed(*args, stdin=None):
    "Runs a command and allows whatever it asks."
    code, out = answered(*args, stdin=stdin)
    assert code == 0, (args[:2], out)
    return out


def answered(*args, stdin=None):
    "Like `allowed`, for a command that may fail: its exit code and its output."
    process = cli(*args, stdin=stdin, wait=False)
    end = time.time() + 90
    while process.poll() is None and time.time() < end:
        if button("allow"):
            card("allow", "")
        time.sleep(0.3)
    if process.poll() is None:
        process.kill()
    out = process.stdout.read()
    return process.wait(), out


def typed(tab, text):
    "Types into a terminal, as an agent the user allows to."
    allowed("tab", "send", str(tab), text, "--enter")


def signed_in(tab):
    "A command runs on the server."
    mark = "m" + secrets.token_hex(4)
    time.sleep(1)
    typed(tab, f"echo {mark[:3]}''{mark[3:]}")
    until(lambda: mark in read(tab), "a shell on the server: " + read(tab)[-600:])


def alerts():
    return json.dumps(dump().get("alerts", ""), ensure_ascii=False)


def watch_processes():
    query = "Get-CimInstance Win32_Process | ForEach-Object { $_.CommandLine }"
    while True:
        lines = run("powershell", "-NoProfile", "-Command", query).stdout
        leaks.extend(hide(line)[:200] for line in lines.splitlines() if any(s in line for s in SECRETS))
        time.sleep(1)


# ---- the cases, in this order


def row_test(name, choice=None):
    "Presses Test in the row of a login in Settings, answers the card about the server's key, gives the row's result."
    send("ssh-row test " + name)
    if choice:
        until(lambda: button(choice) or dump()["ssh_tests"][name] != "running", "Test ends or asks: " + name)
        assert button(choice), f"{name}: no card about the key, the row says {dump()['ssh_tests'][name]!r}"
        card(choice, "Trust the key of")

    def ended():
        state_now = dump()
        assert not any(c["name"] == "ask-allow" for c in state_now["asks"]["corner"]), name + " asks again"
        return state_now["ssh_tests"][name].replace("running", "")

    return until(ended, "Test ends: " + name)


def knows(host):
    "The user's own known-hosts file, where ssh keeps it without a setting, has the key of the host."
    file = os.path.join(os.path.expanduser("~"), ".ssh", "known_hosts")
    return run(os.path.join(SSH, "ssh-keygen.exe"), "-F", f"[{host}]:{PORT}", "-f", file).returncode == 0


def ssh_folder_users():
    "Who the access list of the user's .ssh folder names, without the user, the system and the administrators."
    script = ("$me = [Security.Principal.WindowsIdentity]::GetCurrent().User.Value;"
              "(Get-Acl -LiteralPath $env:SSH_FOLDER).GetAccessRules($true, $true, [Security.Principal.SecurityIdentifier])"
              " | ForEach-Object { $_.IdentityReference.Value }"
              " | Where-Object { $_ -notin $me, 'S-1-5-18', 'S-1-5-32-544' }")
    env = dict(os.environ, SSH_FOLDER=os.path.join(os.path.expanduser("~"), ".ssh"))
    # The workflow's newer PowerShell names its own modules there, which this one cannot load.
    env.pop("PSMODULEPATH", None)
    done = run("powershell", "-NoProfile", "-Command", script, env=env)
    assert done.returncode == 0 and not done.stderr, done.stderr
    return done.stdout.split()


def first_contact():
    "Test and Connect in Settings show the key of a server nobody trusted yet, and keep the answer"
    with open(P("sshconfig")) as f:
        config = f.read()
    # The known-hosts files are where ssh has them without any setting.
    with open(P("sshconfig"), "w") as f:
        f.write(f'Host *\n  IdentityFile "{P("none")}"\n')
    wrong = []
    folder = os.path.join(os.path.expanduser("~"), ".ssh")
    if os.path.isdir(folder):  # as on a new computer
        shutil.rmtree(folder)
    try:
        add("first-pass", "127.0.0.3", secret=PASSWORD)
        allowed("ssh", "add", "--name", "first-key", "--host", "127.0.0.4", "--port", PORT, "--user", USER, "--key", P("open-key"))
        add("first-connect", "127.0.0.5", secret=PASSWORD)
        for name, host in (("first-pass", "127.0.0.3"), ("first-key", "127.0.0.4")):
            try:
                said = row_test(name, "deny")
                assert said.startswith("error: ") and not knows(host), (name, said)
                assert row_test(name, "allow") == "ok" and knows(host), (name, dump()["ssh_tests"], knows(host))
                assert row_test(name) == "ok", (name, dump()["ssh_tests"])
            except Exception as error:  # the other login must be tried too
                wrong.append(repr(error)[:600])
        try:
            before = count("Accepted password")
            send("ssh-row connect first-connect")
            card("allow", "Trust the key of")
            until(lambda: count("Accepted password") > before, "Connect signs in")
            assert knows("127.0.0.5"), "Connect did not keep the key"
        except Exception as error:
            wrong.append(repr(error)[:600])
        # A key that can't be kept: the sign-in goes on, and the row says so.
        known = os.path.join(folder, "known_hosts")
        try:
            allowed("ssh", "add", "--name", "first-unsaved", "--host", "127.0.0.6", "--port", PORT, "--user", USER, "--key", P("open-key"))
            os.chmod(known, stat.S_IREAD)
            said = row_test("first-unsaved", "allow")
            assert said.startswith("ok, ") and "saved" in said and not knows("127.0.0.6"), said
        except Exception as error:
            wrong.append(repr(error)[:600])
        finally:
            if os.path.exists(known):
                os.chmod(known, stat.S_IREAD | stat.S_IWRITE)
        try:
            others = ssh_folder_users()
            assert not others, f"others may open the .ssh folder: {others}"
        except Exception as error:
            wrong.append(repr(error)[:600])
        host_key("cozzle_host_b")
        try:
            for name in ("first-pass", "first-key"):
                said = row_test(name)
                assert said.startswith("error: "), (name, "took a changed key", said)
        except Exception as error:
            wrong.append(repr(error)[:600])
        finally:
            host_key("cozzle_host_a")
    finally:
        with open(P("sshconfig"), "w") as f:
            f.write(config)
    assert not wrong, wrong


def password():
    "a saved password signs in by itself; the list shows no secret"
    add("pass", "127.0.0.1", secret=PASSWORD)
    assert PASSWORD not in cli("ssh", "list")
    before = count("Accepted password")
    # The file list below belongs to the server's remote workspace.
    tab = open_login("pass", "--remote-workspace", trust=True)
    until(lambda: count("Accepted password") > before, "sign-in: " + read(tab)[-600:])
    state["tab"] = tab
    signed_in(tab)
    assert PASSWORD not in read(tab)


def on_server(name):
    "Writes a file into the server account's home, as if somebody else did."
    with open(os.path.join(r"C:\Users", USER, name), "w") as f:
        f.write("hello\n")


def files():
    "the file list of the remote folder signs in by itself too"
    on_server("cz-remote.txt")
    cli("tab", "select", str(state["tab"]))  # a command opens it behind the shown workspace
    names = until(lambda: "cz-remote.txt" in json.dumps(dump("dump-files")), "the remote file in the list", 90)
    assert names and count("Failed password") == 0, "a wrong password was sent"


def locked_files():
    "a locked vault stops the file list without one sign-in; the open terminal stays; unlocked, the list goes on"
    send("lock-vault")
    until(lambda: '"locked": true' in json.dumps(dump()), "the panel says locked")
    try:
        time.sleep(10)
        tried = count("Accepted") + count("Failed")
        on_server("cz-later.txt")
        time.sleep(20)
        assert count("Accepted") + count("Failed") == tried, "a sign-in while the vault was locked"
        assert "cz-later.txt" not in json.dumps(dump("dump-files"))
        signed_in(state["tab"])
    finally:
        send(f"open-vault {P('master')}")
        until(vault_opened, "vault")
    until(lambda: "cz-later.txt" in json.dumps(dump("dump-files")), "the list goes on", 90)


def second():
    "another tab needs no new trust and asks nothing in the terminal"
    tab = open_login("pass")
    signed_in(tab)
    assert "password:" not in read(tab)


def hidden_tab():
    "a tab that is not on screen is read as it is now, also above the screen, while waiting for a text and by reads at once"
    tab = open_login("pass")
    signed_in(tab)
    status = cli("tab", "status", str(tab))
    assert re.search(r'visible"?: *"?hidden', status), ("the tab is on screen", status[:600])
    for turn in range(3):
        typed(tab, f"for i in $(seq 1 120); do echo turn{turn}-line$i; done; echo end''{turn}")
        out = cli("tab", "read", str(tab), "--until", f"(?m)^end{turn}", "--timeout", "30000")
        assert f"end{turn}" in out, (turn, out[-400:])
        above = cli("tab", "read", str(tab), "--lines", "200", "--scrollback")
        assert f"turn{turn}-line1\n" in above.replace("\r", "") and f"turn{turn}-line120" in above, (turn, above[-400:])
    # Reads at the same time all move the view. Nothing is typed before the last one: that would move it to the end.
    typed(tab, "for i in $(seq 1 3000); do echo row$i; done")
    until(lambda: "row3000" in read(tab), "the long output: " + read(tab)[-600:])
    reads = [cli("tab", "read", str(tab), "--lines", "2000", "--scrollback", wait=False) for _ in range(3)]
    for process in reads:
        rows = [line.strip() for line in process.communicate(timeout=120)[0].splitlines() if line.startswith("row")]
        assert len(rows) > 1000 and rows[-1] == "row3000", (len(rows), rows[-3:])
    assert "row3000" in read(tab), read(tab)[-600:]


def sftp():
    "sftp signs in, uploads and downloads"
    with open(P("up.txt"), "w") as f:
        f.write("from this computer\n")
    tab = open_login("pass", "--sftp")
    until(lambda: "sftp>" in read(tab), "sftp prompt: " + read(tab)[-600:])
    local = P("up.txt").replace("\\", "/")
    typed(tab, f"put {local} cz-up.txt")
    until(lambda: "100%" in read(tab), "upload: " + read(tab)[-600:])
    typed(tab, f"get cz-up.txt {local}.back")
    until(lambda: os.path.exists(P("up.txt.back")) and os.path.getsize(P("up.txt.back")) > 10, "download: " + read(tab)[-600:])


def files_tab():
    "the Files tab lists, uploads and downloads a folder; a taken name is left alone, kept beside or replaced"
    here = P("ws/demo-app")
    big = secrets.token_bytes(3_000_000)
    os.makedirs(os.path.join(here, "cz-site", "in ner"))
    for name, data in (("big.bin", big), ("in ner/\ud55c\uae00.txt", b"one\n"), ("empty.txt", b"")):
        with open(os.path.join(here, "cz-site", name), "wb") as f:
            f.write(data)
    allowed("ssh", "put", "pass", os.path.join(here, "cz-site"), "~/")
    out = allowed("ssh", "ls", "pass", "~/cz-site")
    assert "big.bin" in out and "in ner" in out, out
    back = os.path.join(here, "back")
    os.makedirs(back)
    allowed("ssh", "get", "pass", "~/cz-site", back)
    got = os.path.join(back, "cz-site")

    def content(*name):
        with open(os.path.join(got, *name), "rb") as f:
            return f.read()

    assert content("big.bin") == big and content("in ner", "\ud55c\uae00.txt") == b"one\n" and content("empty.txt") == b""
    with open(os.path.join(got, "big.bin"), "wb") as f:
        f.write(b"mine")
    code, out = answered("ssh", "get", "pass", "~/cz-site/big.bin", got)
    assert code and content("big.bin") == b"mine", (code, out)
    allowed("ssh", "get", "pass", "~/cz-site/big.bin", got, "--keep-both")
    assert content("big.bin") == b"mine" and len(os.listdir(got)) == 4, os.listdir(got)
    allowed("ssh", "get", "pass", "~/cz-site/big.bin", got, "--replace")
    assert content("big.bin") == big and len(os.listdir(got)) == 4, os.listdir(got)
    code, out = answered("ssh", "get", "pass", "~/no-such-file", got)
    assert code and "remote ./no-such-file does not exist" in out, (code, out)


def wrong_password():
    "a wrong password is tried once; then the user types it in the terminal"
    add("wrong", "localhost", secret=WRONG)
    before = count("Failed password")
    tab = open_login("wrong", trust=True)
    until(lambda: "was refused" in read(tab), "note: " + read(tab)[-600:])
    assert count("Failed password") == before + 1, count("Failed password") - before
    # With the keyboard: `tab send` would put it on a command line.
    cli("tab", "select", str(tab))
    size = dump()["window"]
    press(size["width"] / 2, size["height"] / 2, PASSWORD + "\n")
    signed_in(tab)
    assert PASSWORD not in read(tab), "the typed password shows"


def sftp_only():
    "Test tells a server that allows only SFTP from one with a shell, and a wrong password is still tried once"
    def access(name):
        return next(line for line in cli("ssh", "list").splitlines() if line.strip().startswith(name + ","))

    add("only-sftp", "127.0.0.7", secret=PASSWORD)
    assert row_test("only-sftp", "allow") == "ok", dump()["ssh_tests"]
    assert "sftp-only" in access("only-sftp"), access("only-sftp")
    # The default shell of this server is bash. `first_contact` tested it.
    assert "shell-and-sftp" in access("first-pass"), access("first-pass")
    allowed("ssh", "edit", "only-sftp", "--password-stdin", stdin=WRONG)
    assert "null" in access("only-sftp"), access("only-sftp")
    before = count("Failed password")
    assert row_test("only-sftp", "allow").startswith("error: ")
    assert count("Failed password") == before + 1, count("Failed password") - before
    allowed("ssh", "remove", "only-sftp")


def key():
    "a key file with a saved passphrase signs in"
    add("key", "127.0.0.2", "--key", P("key"), secret=PASSPHRASE)
    before = count("Accepted publickey")
    tab = open_login("key", trust=True)
    until(lambda: count("Accepted publickey") > before, "sign-in: " + read(tab)[-600:])
    signed_in(tab)


def changed_key():
    "a changed host key gets no password"
    host_key("cozzle_host_b")
    tried = count("Accepted password") + count("Failed password")
    open_login("pass")
    until(lambda: "or the login changed" in alerts(), "warning")
    time.sleep(3)
    assert count("Accepted password") + count("Failed password") == tried, "a password was sent"
    host_key("cozzle_host_a")


def restart():
    "after an app restart a locked vault gives nothing; unlocked, the restored tab asks once and signs in"
    tab = state["tab"]
    # The app tells its address from a local terminal, so one must be in front at the start.
    assert "Error" not in cli("tab", "select", "0")
    time.sleep(5)
    app.kill()
    app.wait()
    run("taskkill", "/f", "/im", "cozzle-cli.exe")
    tried = count("Accepted password") + count("Failed password")
    start_app()
    cli("tab", "select", str(tab))
    card("allow", "Sign in with the SSH login pass")
    time.sleep(5)
    assert count("Accepted password") + count("Failed password") == tried, "a password came from a locked vault"
    say("  locked:", read(tab)[-300:], alerts()[:300])
    # Closing it in front would show the remote folder's next terminal, which asks too.
    cli("tab", "select", "0")
    cli("tab", "close", str(tab))
    send(f"open-vault {P('master')}")
    until(vault_opened, "vault")
    before = count("Accepted password")
    tab = open_login("pass")
    until(lambda: count("Accepted password") > before, "sign-in: " + read(tab)[-600:])
    signed_in(tab)
    state["tab"] = tab


def restored():
    "with the vault open again, a tab restored by a restart asks once and then signs in by itself"
    tab = state["tab"]
    assert "Error" not in cli("tab", "select", "0")
    time.sleep(5)
    app.kill()
    app.wait()
    run("taskkill", "/f", "/im", "cozzle-cli.exe")
    start_app()
    send(f"open-vault {P('master')}")
    until(vault_opened, "vault")
    before = count("Accepted password")
    cli("tab", "select", str(tab))
    card("allow", "Sign in with the SSH login pass")
    until(lambda: count("Accepted password") > before, "sign-in: " + read(tab)[-600:])
    signed_in(tab)


def korean_folder():
    "with Korean letters in the paths of cozzle and its data, Test shows a new server's key and a password signs in"
    global BIN, moved
    # Another saved login for this address would be the same one.
    allowed("ssh", "remove", "first-connect")
    quit_app()
    first, BIN = BIN, P("\ucf54\uc990 \ud3f4\ub354")
    os.makedirs(BIN)
    for name in ("cozzle.exe", "cozzle-cli.exe"):
        shutil.copy(os.path.join(first, name), BIN)
    # For the log: ssh here can't start a program by this path. Once it can, `askpass` in src/ssh_auth.rs may go.
    env = dict(os.environ, SSH_ASKPASS=os.path.join(BIN, "cozzle-cli.exe"), SSH_ASKPASS_REQUIRE="force")
    say("  by its path:", run(os.path.join(SSH, "ssh-keygen.exe"), "-y", "-f", P("key"), env=env).stderr.strip()[-200:])
    # As for a user with a Korean name: the sockets and the known-hosts files of the sign-ins are in there. A path
    # for a socket must stay short.
    moved = {"LOCALAPPDATA": P("\ud64d\uae38\ub3d9"), "XDG_RUNTIME_DIR": ""}
    os.makedirs(moved["LOCALAPPDATA"])
    try:
        start_app()
        send(f"open-vault {P('master')}")
        until(vault_opened, "vault")
        # The tab of `restored` came back too. It asks before anything else can.
        before = count("Accepted password")
        cli("tab", "select", str(state["tab"]))
        card("allow", "Sign in with the SSH login pass")
        until(lambda: count("Accepted password") > before, "the restored tab signs in: " + read(state["tab"])[-600:])
        add("korean", "127.0.0.5", secret=PASSWORD)
        said = row_test("korean", "allow")
        assert said == "ok", said
        before = count("Accepted password")
        tab = open_login("korean", "--remote-workspace")
        until(lambda: count("Accepted password") > before, "sign-in: " + read(tab)[-600:])
        signed_in(tab)
        # The file list signs in on its own.
        on_server("cz-korean.txt")
        cli("tab", "select", str(tab))
        until(lambda: "cz-korean.txt" in json.dumps(dump("dump-files")), "the remote file in the list", 90)
        allowed("ssh", "ls", "korean", "~/")
        assert os.path.isdir(os.path.join(moved["LOCALAPPDATA"], "cozzle", "pty")), os.listdir(moved["LOCALAPPDATA"])
    except Exception as error:
        # Said now: the restart below can fail too.
        say("  in that folder:", repr(error)[:1500])
        raise
    finally:
        # The next start tells its address only with a local terminal in front, also after a failure.
        try:
            quit_app()
        except Exception as error:
            say("  no local terminal in front:", repr(error)[:300])
            app.kill()
            app.wait()
            run("taskkill", "/f", "/im", "cozzle-cli.exe")
        BIN, moved = first, {}
        start_app()
        send(f"open-vault {P('master')}")
        until(vault_opened, "vault")


def fingerprint(folder):
    "As src/ext_consent.rs makes it, for a folder without folders."
    all_ = hashlib.sha256(b"extension\0")
    for name in sorted(os.listdir(folder)):
        with open(os.path.join(folder, name), "rb") as f:
            data = f.read()
        for part in (name.encode(), data):
            all_.update(struct.pack("<Q", len(part)) + part)
    return all_.hexdigest()


def quit_app():
    "With a local terminal in front, from which the next start tells its address."
    assert "Error" not in cli("tab", "select", "0")
    time.sleep(5)
    app.kill()
    app.wait()
    run("taskkill", "/f", "/im", "cozzle-cli.exe")


def forged_extension():
    "an extension added by another program does not run; with a forged consent it runs, but no saved login is filled"
    def planted(name):
        folder = P(f"home/.config/cozzle/extensions/{name}")
        os.makedirs(folder)
        with open(os.path.join(folder, "manifest.json"), "w", newline="") as f:
            json.dump({"manifest_version": 3, "name": name, "version": "1",
                       "content_scripts": [{"matches": ["https://localhost/*"], "js": ["a.js"]}]}, f)
        with open(os.path.join(folder, "a.js"), "w", newline="") as f:
            f.write(f'document.body.append(" {name} ran")')
        return fingerprint(folder)
    planted("silent")
    forged = planted("forged")
    with open(P("home/.config/cozzle/extension-consents.json"), "w") as f:
        json.dump({forged: {"on": True, "marks": ["00"]}}, f)
    quit_app()
    start_app()
    send(f"open-vault {P('master')}")
    until(vault_opened, "vault")
    # The first tab may come before the extension is loaded.
    tab = opened(allowed("browser", "open", state["site"] + "/robot", "--new"))
    time.sleep(5)
    allowed("browser", "goto", state["site"] + "/robot", "--tab", tab)
    until(lambda: "forged ran" in cli("browser", "text", "--tab", tab), "the extension in the page", 30)
    assert "silent ran" not in cli("browser", "text", "--tab", tab)
    code, out = answered("browser", "login", "--account", "robot", "--submit", "--tab", tab)
    say("  refused:", code, out[-300:])
    assert code and "forged" in out and "Settings" in out, out


def blocking_rules():
    "an extension with blocking rules works and logins are filled; an extra file or a changed index holds them back"
    quit_app()
    shutil.rmtree(P("home/.config/cozzle/extensions"))
    os.remove(P("home/.config/cozzle/extension-consents.json"))
    source, folder = P("rules"), P("home/.config/cozzle/extensions/rules")
    os.makedirs(source)
    rule = {"id": 1, "priority": 1, "action": {"type": "block"}, "condition": {"urlFilter": "/blocked"}}
    manifest = {"manifest_version": 3, "name": "rules", "version": "1", "permissions": ["declarativeNetRequest"],
                "declarative_net_request": {"rule_resources": [{"id": "r", "enabled": True, "path": "rules.json"}]},
                "content_scripts": [{"matches": ["https://localhost/*"], "js": ["a.js"]}]}
    script = """const say = (text) => document.body.append(" rules " + text);
say("ran");
for (const path of ["/open", "/blocked"]) fetch(path).then(() => say("let through " + path), () => say("stopped " + path));"""
    for name, text in (("manifest.json", json.dumps(manifest)), ("rules.json", json.dumps([rule])), ("a.js", script)):
        with open(os.path.join(source, name), "w", newline="") as f:
            f.write(text)

    def inside():
        return sorted(os.path.relpath(os.path.join(base, name), folder).replace("\\", "/")
                      for base, _, names in os.walk(folder) for name in names)

    def started():
        start_app()
        send(f"open-vault {P('master')}")
        until(vault_opened, "vault")

    def login(what):
        "Opens the page, where the rules must work, and asks for the saved login."
        tab = opened(allowed("browser", "open", state["site"] + "/robot", "--new"))
        time.sleep(5)
        allowed("browser", "goto", state["site"] + "/robot", "--tab", tab)
        text = until(lambda: next((t for t in [cli("browser", "text", "--tab", tab)] if t.count("rules ") > 2), None),
                     "the extension in the page; files: " + str(inside()), 30)
        assert "rules stopped /blocked" in text and "rules let through /open" in text, text[-600:]
        say("  ", what, "| files:", inside())
        return tab

    def fill(tab):
        return answered("browser", "login", "--account", "robot", "--submit", "--tab", tab)

    started()
    # The user's own click on Add.
    say("  install:", answered("browser", "extensions", "install", source))
    # The command opens nothing by itself. Ctrl+Shift+comma opens Settings; Windows names that key "<".
    send("key ctrl-<")
    x, y = until(lambda: dump().get("ext_agree"), "the view that asks")
    send("wait 1500", "draw", f"move {int(x)} {int(y)}", "wait 50", f"down {int(x)} {int(y)}", f"up {int(x)} {int(y)}")
    until(lambda: os.path.isdir(folder), "the extension after the click")
    for what in ("added", "next start"):
        tab = login(what)
        code, out = fill(tab)
        assert code == 0, (what, out[-600:])
        if what == "added":
            quit_app()
            started()
    index = os.path.join(folder, "_metadata", "generated_indexed_rulesets", "_ruleset1")
    for what, path in (("extra file", os.path.join(folder, "_metadata", "extra.js")), ("changed index", index)):
        tab = login("before: " + what)
        with open(path, "ab") as f:
            f.write(b"x")
        code, out = fill(tab)
        say("  ", what, "| refused:", code, out[-300:])
        assert code and "rules" in out and "estart" in out, out
        quit_app()
        started()
    # The index of an earlier run does not count: it was made again, and the login is filled.
    code, out = fill(login("after the changes"))
    assert code == 0, out[-600:]


def changed_while_closed():
    "an extension changed while cozzle was closed runs in no page of the next start, not even in the first"
    quit_app()
    with open(P("home/.config/cozzle/extensions/rules/a.js"), "a", newline="") as f:
        f.write('\nsay("changed");')
    start_app()
    send(f"open-vault {P('master')}")
    until(vault_opened, "vault")
    tab = opened(allowed("browser", "open", state["site"] + "/robot", "--new"))
    text = cli("browser", "text", "--tab", tab)
    assert "Sign in" in text, ("the command answered before the page was there", text[-600:])
    time.sleep(5)
    text, listed = cli("browser", "text", "--tab", tab), cli("browser", "extensions")
    say("  ", listed)
    assert "rules " not in text, text[-600:]
    assert re.search(r'rules,rules,"1",\w+,true,', listed), listed
    # Nothing of it runs, so it does not hold the login back.
    code, out = answered("browser", "login", "--account", "robot", "--submit", "--tab", tab)
    assert code == 0, out[-600:]


def vault_opened():
    "Whether the vault is open again since the last call that said so."
    done = app_log().count("open-vault: Ok")
    is_new = done > state.get("opened", 0)
    state["opened"] = done
    return is_new


# ---- the browser


def totp(at):
    digest = hmac.new(base64.b32decode(TOTP), (int(at) // 30).to_bytes(8, "big"), hashlib.sha1).digest()
    cut = digest[-1] & 15
    return f"{(int.from_bytes(digest[cut:cut + 4], 'big') & 0x7FFFFFFF) % 10**6:06}"


class Site(http.server.BaseHTTPRequestHandler):
    "Signs `hand` in with a password, and `robot` with a password and then a one-time code."

    FORM = """<form method=post action=/in><input name=user autocomplete=username autofocus>
        <input name=word type=password autocomplete=current-password><button>Sign in</button></form>
        <script>onclick = (e) => e.target.matches("input,button") || document.querySelector("input").focus()</script>"""
    CODE = """<form method=post action=/code><input name=code autocomplete=one-time-code inputmode=numeric
        maxlength=6><button>Verify</button></form>"""

    def page(self, body, status=200):
        data = f"<!doctype html><title>Site</title><body style='height:100vh'>{body}".encode()
        self.send_response(status)
        self.send_header("Content-Type", "text/html")
        self.send_header("Content-Length", str(len(data)))
        self.end_headers()
        self.wfile.write(data)

    def do_GET(self):
        if self.path == "/slow":
            time.sleep(3)
            return self.page("after a while")
        if self.path == "/jump":
            return self.page("<script>location = '/slow'</script>")
        if self.path == "/missing":
            return self.page("Not here", 404)
        self.page(self.FORM)

    def do_POST(self):
        text = self.rfile.read(int(self.headers["Content-Length"])).decode()
        field = {k: v[0] for k, v in urllib.parse.parse_qs(text).items()}
        if self.path == "/code":
            good = field.get("code") in (totp(time.time()), totp(time.time() - 30))
            return self.page("Welcome robot" if good else "Wrong code")
        if field.get("word") != SITE:
            return self.page("Wrong password")
        self.page(self.CODE if field.get("user") == "robot" else "Welcome " + field.get("user", ""))

    def log_message(self, *_):
        pass


def start_site(pem):
    server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Site)
    context = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
    context.load_cert_chain(pem)
    server.socket = context.wrap_socket(server.socket, server_side=True)
    threading.Thread(target=server.serve_forever, daemon=True).start()
    return f"https://localhost:{server.server_address[1]}"


def page():
    "What the app says about the browser tab in front."
    state = dump()
    found = [t["page"] for t in state["tabs"] if t.get("page") and t["page"].get("shown")]
    return (found or [{}])[0], state


def app_window():
    "The app's window and the width of its content in pixels."
    user32 = ctypes.windll.user32
    user32.SetProcessDPIAware()
    windows = []

    @ctypes.WINFUNCTYPE(wintypes.BOOL, wintypes.HWND, wintypes.LPARAM)
    def each(window, _):
        pid = wintypes.DWORD()
        user32.GetWindowThreadProcessId(window, ctypes.byref(pid))
        if pid.value == app.pid and user32.IsWindowVisible(window):
            area = wintypes.RECT()
            user32.GetClientRect(window, ctypes.byref(area))
            windows.append((area.right * area.bottom, area.right, window))
        return True

    user32.EnumWindows(each, 0)
    _, width, window = max(windows, key=lambda w: w[0])
    return window, width


def web_views():
    "Where the system shows a web view in the app's window: [x, y, width, height] in the app's units."
    user32 = ctypes.windll.user32
    window, width = app_window()
    scale = width / dump()["window"]["width"]
    found = []

    @ctypes.WINFUNCTYPE(wintypes.BOOL, wintypes.HWND, wintypes.LPARAM)
    def each(child, _):
        name = ctypes.create_unicode_buffer(64)
        user32.GetClassNameW(child, name, 64)
        if name.value == "WRY_WEBVIEW" and user32.IsWindowVisible(child):
            area = wintypes.RECT()
            user32.GetWindowRect(child, ctypes.byref(area))
            at = wintypes.POINT(area.left, area.top)
            user32.ScreenToClient(window, ctypes.byref(at))
            found.append([round(v / scale) for v in (at.x, at.y, area.right - area.left, area.bottom - area.top)])
        return True

    user32.EnumChildWindows(window, each, 0)
    return found


def press(x, y, keys):
    "Clicks in the app's window and types, as the system's own input: a page trusts only that."
    user32 = ctypes.windll.user32
    window, width = app_window()
    user32.SetForegroundWindow(window)
    time.sleep(1)
    scale = width / dump()["window"]["width"]
    at = wintypes.POINT(int(x * scale), int(y * scale))
    user32.ClientToScreen(window, ctypes.byref(at))
    user32.SetCursorPos(at.x, at.y)
    for flag in (2, 4):  # left button down, up
        user32.mouse_event(flag, 0, 0, 0, 0)
        time.sleep(0.1)
    time.sleep(1)
    for key in keys:
        code = {"\t": 9, "\n": 13}.get(key)
        scan = user32.VkKeyScanW(ctypes.c_wchar(key)) if code is None else code
        shift = scan & 0x100
        if shift:
            user32.keybd_event(16, 0, 0, 0)
        user32.keybd_event(scan & 0xFF, 0, 0, 0)
        user32.keybd_event(scan & 0xFF, 0, 2, 0)
        if shift:
            user32.keybd_event(16, 0, 2, 0)
        time.sleep(0.03)


def browser_login():
    "a saved site login is filled and submitted, and its one-time code after it"
    allowed("browser", "login", "save", "--site", state["site"], "--username", "robot", "--password-stdin",
            "--totp-secret-stdin", stdin=f"{SITE}\n{TOTP}\n")
    allowed("browser", "open", state["site"] + "/robot", "--new")
    out = allowed("browser", "login", "--account", "robot", "--submit")
    assert "needs-2fa" in out, out
    out = allowed("browser", "otp", "--submit")
    until(lambda: "Welcome robot" in cli("browser", "text"), "signed in: " + out)
    assert not any(s in out for s in SECRETS)


def page_loads():
    "a page command answers when the page is there, or with the reason why not"
    def fails_with(*args):
        code, out = answered("browser", *args, "--tab", tab)
        assert code, (args, out)
        say("  ", *args, "|", out.strip()[-200:])
        return out

    def shows(text, *args):
        allowed("browser", *args, "--tab", tab)
        assert text in cli("browser", "text", "--tab", tab), (args, text)

    site = state["site"]
    tab = opened(allowed("browser", "open", site + "/again", "--new", "--session", "loads"))
    start = time.time()
    # cozzle says it at once, in its own words; a wait for a load that never starts would take longer.
    assert "forward: " in fails_with("forward") and time.time() - start < 10
    shows("Sign in", "reload")
    shows("after a while", "goto", site + "/slow")
    shows("after a while", "goto", site + "/slow#x")
    shows("Sign in", "goto", site + "/again")
    shows("after a while", "back")
    shows("Sign in", "forward")
    shows("after a while", "goto", site + "/jump")
    shows("Not here", "goto", site + "/missing")
    fails_with("goto", "http://127.0.0.1:1/")
    fails_with("goto", "http://no-such-host.invalid/")


def closed_tab():
    "the page of a tab closed while a command runs in it leaves the window"
    def in_view(*tabs):
        "The app shows the pages of `tabs`, and the system shows the web views of the shown pages and no other."
        pages = {str(t["id"]): t["page"]["bounds"] for t in dump()["tabs"] if t.get("page") and t["page"]["shown"]}
        views = web_views()
        say("  web views:", views, "| pages:", pages)
        return pages.keys() >= set(tabs) and len(views) == len(pages) and all(
            abs(a - b) <= 2 for view, page in zip(sorted(views), sorted(pages.values())) for a, b in zip(view, page))

    site = state["site"]
    first = opened(allowed("browser", "open", site + "/again", "--new", "--focus"))
    until(lambda: in_view(first), "the first page", 20)
    second = opened(allowed("browser", "open", site + "/missing", "--new", "--split"))
    until(lambda: in_view(first, second), "a page in each pane", 20)
    waiting = cli("browser", "wait", "#never", "--timeout", "90000", "--tab", first, wait=False)
    try:
        time.sleep(3)
        cli("tab", "select", first)
        send("key ctrl-shift-w")  # as the user closes it
        until(lambda: first not in [str(t["id"]) for t in dump()["tabs"]], "the tab closes", 20)
        code, out = answered("tab", "close", first)
        assert code, ("a closed tab closed again", out)
        cli("tab", "select", second)
        allowed("browser", "device", "mobile", "--tab", second)
        for _ in range(2):
            allowed("browser", "screenshot", "--full", "--tab", second)
        until(lambda: in_view(second), "no web view but those of the pages in view", 20)
        assert waiting.poll() is None, "the command ended, so nothing held the closed page"
    finally:
        waiting.kill()
        allowed("browser", "device", "fit", "--tab", second)
        # The next cases use the page in view, so there must be one pane again.
        allowed("tab", "close", second)
    until(lambda: len(web_views()) == 1 and web_views()[0][3] > 400, "one pane again", 20)


def save_bar():
    "after a sign-in by hand the save bar offers to save it, and then it fills"
    allowed("browser", "open", state["site"] + "/hand", "--new", "--focus")
    shown, _ = page()
    x, y, w, h = shown["bounds"]
    press(x + w / 2, y + h / 2, f"hand\t{SITE}\n")
    until(lambda: "Welcome hand" in cli("browser", "text"), "sign-in by hand")
    until(lambda: page()[0].get("save_offer"), "save bar", 20)
    send("save-login")
    until(lambda: "hand" in cli("browser", "logins"), "the login in the list")
    allowed("browser", "open", state["site"] + "/again", "--new")
    allowed("browser", "login", "--account", "hand", "--submit")
    until(lambda: "Welcome hand" in cli("browser", "text"), "filled")


def opened(out):
    "The tab that `browser open` made. Without it a command goes to the tab of the default session."
    return re.search(r"tab: (\d+)", out).group(1)


def named_session():
    "a named browser session fills a saved login too"
    out = allowed("browser", "open", state["site"] + "/robot", "--new", "--session", "qa")
    out = allowed("browser", "login", "--account", "robot", "--submit", "--tab", opened(out))
    assert "needs-2fa" in out, out


POLICY = r"HKLM\Software\Policies\Buzzle\cozzle"


def second_app():
    "a second cozzle opens the session the first one holds; with another extension option it fails but goes on"
    global app, cli_env, me
    first = app, cli_env
    try:
        for me, has_other_option in (("2", False), ("3", True)):
            make_home()
            if has_other_option:
                run("reg", "add", POLICY, "/v", "extensions", "/t", "REG_DWORD", "/d", "0", "/f", check=True)
            start_app(P("ws/demo-app"))
            began = time.time()
            code, out = answered("browser", "open", state["site"] + "/again", "--new", "--session", "qa")
            say("  other option:", has_other_option, "| exit", code, f"after {time.time() - began:.0f} s:", out[-300:])
            assert dump()["tabs"], "the app does not answer"
            if has_other_option:
                assert "didn't answer" in out + json.dumps(dump(), ensure_ascii=False) + app_log(), "no error text"
            else:
                assert code == 0 and "Sign in" in cli("browser", "text", "--tab", opened(out)), out
            app.kill()
            app.wait()
    finally:
        run("reg", "delete", POLICY, "/f")
        if app is not first[0] and app.poll() is None:
            app.kill()
        (app, cli_env), me = first, ""
    assert dump()["tabs"], "the first app does not answer"


def session_cookies():
    """sign-ins outlive the last tab, a quit and a kill as they were, in cookies with and without an expiry and in
    localStorage; a sign-out or clearing site data ends them"""
    token = secrets.token_hex(12)
    # Tells only names: the web view may keep a copy of a page on disk.
    shown = """<!doctype html><title>Cookies</title><body>sent: %s; <script>
        document.body.append("script: " + document.cookie.split("; ").map((c) => c.split("=")[0]).sort().join(" ") + ".")
        document.body.append(" stored: " + Object.keys(localStorage).join(" ") + ".")
        </script>"""

    class Page(http.server.BaseHTTPRequestHandler):
        def do_GET(self):
            sent = [c.split("=")[0] for c in self.headers.get("Cookie", "").split("; ") if c.endswith("=" + token)]
            body = shown % " ".join(sorted(sent))
            if self.path == "/jump":
                body = f"<script>location = '{main}/app/see'</script>"
            if self.path == "/in":
                body = "<script>localStorage.draft = 1</script>" + body
            self.send_response(200)
            self.send_header("Content-Type", "text/html")
            self.send_header("Content-Length", str(len(body)))
            if self.path == "/in":
                for cookie in ("host={}; Path=/app; HttpOnly; SameSite=Strict", "plain={}; Path=/",
                               "lasting={}; Path=/; Max-Age=86400",
                               "shared={}; Path=/; Domain=a.localhost; SameSite=Lax"):
                    self.send_header("Set-Cookie", cookie.format(token))
            if self.path == "/app/out":
                self.send_header("Set-Cookie", "host=; Path=/app; Max-Age=0")
            self.end_headers()
            self.wfile.write(body.encode())

        def log_message(self, *_):
            pass

    server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Page)
    threading.Thread(target=server.serve_forever, daemon=True).start()
    # The browser engine finds every name below localhost on this machine.
    main, below, other = (f"http://{name}.localhost:{server.server_address[1]}" for name in ("a", "sub.a", "b"))
    config = P("home/.config/cozzle")
    sealed = {"": os.path.join(config, "browser-session-cookies.sealed"),
              "keep": os.path.join(config, "browser-sessions", "keep.sealed")}

    def opens(url, session="keep"):
        return opened(allowed("browser", "open", url, "--new", *(["--session", session] if session else [])))

    def text(tab):
        return until(lambda: next((t for t in [cli("browser", "text", "--tab", tab)] if "script:" in t), None), "the page")

    def sees(tab, url, expect):
        allowed("browser", "goto", url, "--tab", tab)
        found = text(tab)
        assert expect in found, (url, expect, found[-300:])

    def all_there(tab):
        sees(tab, main + "/app/see", "sent: host lasting plain shared; script: lasting plain shared. stored: draft.")
        sees(tab, main + "/see", "sent: lasting plain shared; script: lasting plain shared. stored: draft.")
        sees(tab, below + "/app/see", "sent: shared; script: shared.")
        # From another site a Strict cookie stays out.
        allowed("browser", "goto", other + "/jump", "--tab", tab)
        until(lambda: "sent: lasting plain shared;" in cli("browser", "text", "--tab", tab), "the page after another site")

    def restart_app():
        quit_app()
        start_app()

    def close_window():
        "Quits as the user does. The local terminal in front tells the next start's address."
        WM_CLOSE = 0x10
        ctypes.windll.user32.PostMessageW(app_window()[0], WM_CLOSE, 0, 0)
        assert app.wait(60) == 0, app.returncode

    tab = opens(main + "/in")
    all_there(tab)
    until(lambda: os.path.exists(sealed["keep"]), "the saved copy")
    cli("tab", "close", tab)
    lock = P("local/Cozzle/browser-sessions/keep/EBWebView/lockfile")
    until(lambda: not os.path.exists(lock), "the end of the session's browser process")
    # The first page of the new process already gets them.
    tab = opens(main + "/app/see")
    assert "sent: host lasting plain shared;" in text(tab), ("after the last tab closed", text(tab)[-300:])
    all_there(tab)

    restart_app()
    tab = opens(main + "/app/see")
    assert "sent: host lasting plain shared;" in text(tab), ("after a restart", text(tab)[-300:])
    all_there(tab)
    assert "sent: ; script: ." in text(opens(main + "/app/see", "")), "another session's cookies"
    for base, _, names in os.walk(config):
        for name in names:
            with open(os.path.join(base, name), "rb") as f:
                assert token.encode() not in f.read(), "a cookie in plain text in " + name

    before = os.path.getmtime(sealed["keep"])
    allowed("browser", "goto", main + "/app/out", "--tab", tab)
    until(lambda: os.path.getmtime(sealed["keep"]) != before, "the copy after the sign-out")
    restart_app()
    tab = opens(main + "/app/see")
    assert "sent: lasting plain shared;" in text(tab), ("after a sign-out and a restart", text(tab)[-300:])

    # A cookie that only the save at a normal quit can have kept: no page loads after it, and the save of every
    # 10 seconds did not come in between, or the file would have changed. Then the next name gets its turn.
    # The setting keeps the question about running terminals away, which would hold the quit back.
    allowed("settings", "set", "terminalConfirmClose", "false")
    assert "Error" not in cli("tab", "select", "0")
    for name in ("late0", "late1", "late2", "late3", "late4"):
        before = os.path.getmtime(sealed["keep"])
        allowed("browser", "eval", f"document.cookie = '{name}={token}; Path=/'", "--tab", tab)
        if os.path.getmtime(sealed["keep"]) == before:
            break
    else:
        raise AssertionError("a save came right after each cookie")
    close_window()
    assert os.path.getmtime(sealed["keep"]) != before, "nothing was saved at the quit"
    start_app()
    found = text(opens(main + "/app/see"))
    sent = re.search(r"sent: ([^;]*);", found).group(1).split()
    assert {name, "lasting", "plain", "shared"} <= set(sent) and "host" not in sent, ("after a normal quit", found[-300:])

    opens(main + "/in", "")
    until(lambda: os.path.exists(sealed[""]), "the saved copy of the default session")
    allowed("browser", "clear-data")
    assert not [path for path in sealed.values() if os.path.exists(path)], "a saved copy is left"
    restart_app()
    for session in sealed:
        found = text(opens(main + "/app/see", session))
        assert "sent: ; script: . stored: ." in found, ("after clearing site data", session, found[-300:])


state = {}


def main():
    global leaks
    setup()
    host_key("cozzle_host_a")
    threading.Thread(target=watch_processes, daemon=True).start()
    start_app(P("ws/demo-app"))
    send(f"open-vault {P('master')}")
    until(vault_opened, "vault")
    state["site"] = start_site(sys.argv[1])
    for case in (first_contact, password, files, locked_files, second, hidden_tab, sftp, files_tab, wrong_password, sftp_only, key, changed_key, browser_login, page_loads, closed_tab, save_bar, named_session, second_app, restart, restored,
                 korean_folder, forged_extension, blocking_rules, changed_while_closed, session_cookies):
        try:
            case()
            say("ok  ", case.__name__, "-", case.__doc__)
        except Exception as error:  # one failed case must not hide the others
            fails.append(case.__name__)
            say("FAIL", case.__name__, "-", repr(error)[:1500])
            say("  server:", server_log()[-1200:])
            try:
                state_now = dump()
                say("  remote:", json.dumps(state_now.get("remote"))[:600])
                say("  alerts:", json.dumps(state_now.get("alerts"))[:600], "asks:", json.dumps(state_now["asks"])[:900])
                while button("deny"):
                    card("deny", "")
            except Exception as error:
                say("  no state:", repr(error)[:300])
    os.remove(P("master"))
    hits = []
    for base, _, names in os.walk(tmp):
        for name in names:
            try:
                with open(os.path.join(base, name), "rb") as f:
                    data = f.read()
            except OSError:
                continue
            if any(s.encode() in data or s.encode("utf-16-le") in data for s in SECRETS):
                hits.append(os.path.join(base, name))
    say("secret in files:", hits, "| in command lines:", leaks[:3])
    if hits or leaks:
        fails.append("leak")


try:
    main()
finally:
    if app and app.poll() is None:
        run("taskkill", "/t", "/f", "/pid", str(app.pid))
    if fails or sys.exc_info()[0]:
        say("---- app log")
        say("\n".join([line for line in app_log().splitlines() if not line.startswith("took")][-400:]))
        say("---- server log")
        say(server_log()[-4000:])
    shutil.rmtree(tmp, ignore_errors=True)
say("FAILED" if fails else "ALL OK", fails)
sys.exit(bool(fails))
