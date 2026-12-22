#!/usr/bin/env python3
"""Watches the age of the pinned Chromium engine.

    scripts/engine-age.py [YYYY-MM-DD]            prints an issue body when the engine needs raising, else nothing
    scripts/engine-age.py --check [YYYY-MM-DD]    the merge and release check: warns first, then fails
    scripts/engine-age.py --test                  tests this script

The date stands for today. cozzle opens no new Chromium tabs once its engine is too old (`REFUSED_DAYS` in
src/cef_store.rs), and people get a newer one only through a cozzle release, so the issue comes a month earlier.

Chromium publishes security fixes nearly every week. An engine at the limit therefore has known holes, and the
check fails from that day on. A pull request that raises the engine passes, because the check reads the date in the
pull request itself. For an urgent change that has nothing to do with the engine, `[chromium-engine]` in
engine-advisories.toml puts the check off for up to two weeks, with a reason. The app keeps its own limit: it opens
no tab with such an engine, whatever that entry says.
"""

import datetime
import pathlib
import re
import sys
import tomllib

REMIND_DAYS = 30
WARN_DAYS_BEFORE = 14
POSTPONE_DAYS = 14

ROOT = pathlib.Path(__file__).resolve().parent.parent


def constant(file, pattern):
    found = re.search(pattern, (ROOT / file).read_text(encoding="utf-8"), re.M)
    if not found:  # A silent miss would mean no reminder.
        sys.exit(f"engine-age: {pattern} is not in {file}")
    return found[1]


def reminder(version, published, last, today):
    """The issue body, or None while it is too early."""
    if (today - published).days < REMIND_DAYS:
        return None
    return (
        f"The pinned Chromium engine {version} was published on {published}. From **{last}** on, cozzle opens "
        f"no new tabs with it and the required `deny` check fails on every pull request that does not raise it "
        f"({max((last - today).days, 0)} days left).\n\n"
        "Raise the engine as `docs/MAINTAINING.md` describes (Upgrading the Chromium engine) and release cozzle "
        "before that day. Close this issue after the release. The daily upstream watch keeps the text current."
    )


def verdict(last, today, postponed):
    """("ok" | "warn" | "fail", what to say)."""
    how = "raise it as docs/MAINTAINING.md describes (Upgrading the Chromium engine)"
    if today < last:
        left = (last - today).days
        if left > WARN_DAYS_BEFORE:
            return "ok", f"{left} days until the Chromium engine is too old"
        return "warn", f"the Chromium engine is too old from {last} on ({left} days left); {how}"
    if not postponed:
        return "fail", f"the Chromium engine is too old since {last}; {how}"
    until = postponed.get("postponed_until")
    if type(until) is not datetime.date or not str(postponed.get("reason", "")).strip():
        return "fail", "[chromium-engine] in engine-advisories.toml needs postponed_until (a date) and a reason"
    if (until - today).days > POSTPONE_DAYS:
        return "fail", f"[chromium-engine] in engine-advisories.toml may put the check off for {POSTPONE_DAYS} days at most"
    if today > until:
        return "fail", f"the Chromium engine is too old since {last}, and it was put off only until {until}; {how}"
    return "warn", f"the Chromium engine is too old since {last}, put off until {until}: {postponed['reason'].strip()}"


def test():
    day = datetime.date.fromisoformat
    published, last = day("2027-01-01"), day("2027-03-02")

    def state(today, postponed=None):
        return verdict(last, day(today), postponed)[0]

    assert [state(d) for d in ("2027-02-15", "2027-02-16", "2027-03-01")] == ["ok", "warn", "warn"]
    assert [state(d) for d in ("2027-03-02", "2027-06-01")] == ["fail", "fail"]
    # A pull request that raises the engine brings a new date and passes on the day the others are stopped.
    assert verdict(day("2027-04-30"), day("2027-03-02"), None)[0] == "ok"
    put_off = {"postponed_until": day("2027-03-10"), "reason": "An urgent fix for the terminal."}
    assert [state(d, put_off) for d in ("2027-03-02", "2027-03-10", "2027-03-11")] == ["warn", "warn", "fail"]
    for broken in [
        {"postponed_until": day("2027-03-10")},
        {"postponed_until": day("2027-03-10"), "reason": " "},
        {"postponed_until": "soon", "reason": "x"},
        {"postponed_until": day("2027-03-17"), "reason": "too long"},
    ]:
        assert state("2027-03-02", broken) == "fail", broken
    assert reminder("1", published, last, day("2027-01-30")) is None
    # The issue is open well before the check warns.
    assert "2027-03-02" in reminder("1", published, last, day("2027-01-31"))
    print("engine-age: tests passed")


def main():
    args = sys.argv[1:]
    if args == ["--test"]:
        return test()
    check = args[:1] == ["--check"]
    dates = args[1:] if check else args
    utc = datetime.timezone.utc
    today = datetime.date.fromisoformat(dates[0]) if dates else datetime.datetime.now(utc).date()
    version = constant("src/cef_runtime.rs", r'^pub const VERSION: &str = "([^"]+)";')
    published = int(constant("src/cef_store.rs", r"^const PUBLISHED: u64 = ([\d_]+);"))
    published = datetime.datetime.fromtimestamp(published, utc).date()
    last = published + datetime.timedelta(days=int(constant("src/cef_store.rs", r"^const REFUSED_DAYS: u64 = (\d+);")))
    if not check:
        body = reminder(version, published, last, today)
        if body:
            print(body)
        return
    with open(ROOT / "engine-advisories.toml", "rb") as file:
        state, text = verdict(last, today, tomllib.load(file).get("chromium-engine"))
    if state == "fail":
        sys.exit(f"engine-age: {text}")
    # `::warning::` puts the text on the run's page.
    print(f"::warning title=Chromium engine::{text}" if state == "warn" else f"engine-age: {text}")


if __name__ == "__main__":
    main()
