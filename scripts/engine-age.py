#!/usr/bin/env python3
"""Print an issue body when the pinned Chromium engine needs a newer version soon, else nothing.

cozzle opens no new Chromium tabs once its engine is too old (`REFUSED_DAYS` in src/cef_store.rs), and
people get a newer one only through a cozzle release. This starts early enough for that.
Usage: scripts/engine-age.py [today as YYYY-MM-DD]
"""

import datetime
import pathlib
import re
import sys

REMIND_DAYS = 30

root = pathlib.Path(__file__).resolve().parent.parent


def constant(file, pattern):
    found = re.search(pattern, (root / file).read_text(encoding="utf-8"), re.M)
    if not found:  # A silent miss would mean no reminder.
        sys.exit(f"engine-age: {pattern} is not in {file}")
    return found[1]


version = constant("src/cef_runtime.rs", r'^pub const VERSION: &str = "([^"]+)";')
published = int(constant("src/cef_store.rs", r"^const PUBLISHED: u64 = ([\d_]+);"))
refused = int(constant("src/cef_store.rs", r"^const REFUSED_DAYS: u64 = (\d+);"))
utc = datetime.timezone.utc
published = datetime.datetime.fromtimestamp(published, utc).date()
today = datetime.date.fromisoformat(sys.argv[1]) if len(sys.argv) > 1 else datetime.datetime.now(utc).date()
last = published + datetime.timedelta(days=refused)
if (today - published).days >= REMIND_DAYS:
    print(
        f"The pinned Chromium engine {version} was published on {published}. From **{last}** on, cozzle opens "
        f"no new tabs with it ({max((last - today).days, 0)} days left).\n\n"
        "Raise the engine as `docs/MAINTAINING.md` describes (Upgrading the Chromium engine) and release cozzle "
        "before that day. Close this issue after the release. The daily upstream watch keeps the text current."
    )
