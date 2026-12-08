#!/usr/bin/env python3
"""Render a README badge as a flat SVG that looks like the shields.io "flat" style.

Usage: badge_svg.py scorecard 7.8 | badge_svg.py downloads 389 | badge_svg.py --check
Used by .github/workflows/badges.yml so the README does not depend on a badge service.
"""
import sys

# Character widths of the shields.io text font (Verdana 11 px) in 1/20 px, measured from its badges.
WIDTH_20 = {
    " ": 78, ".": 81, **dict.fromkeys("0123456789", 139),
    "a": 133, "b": 137, "c": 115, "d": 137, "e": 131, "f": 77, "g": 137, "h": 139, "i": 61,
    "j": 75, "k": 131, "l": 61, "m": 213, "n": 139, "o": 133, "p": 137, "q": 137, "r": 93,
    "s": 115, "t": 87, "u": 139, "v": 131, "w": 181, "x": 131, "y": 131, "z": 115,
}

# shields.io named colors.
BRIGHTGREEN, GREEN, YELLOWGREEN, YELLOW, RED = "#4b0", "#67ac09", "#95991a", "#d8b800", "#dd4343"


def text_width(text):
    # Like shields.io: whole pixels, rounded up to an odd number so the text centers on a pixel.
    width = sum(WIDTH_20[c] for c in text) // 20
    return width if width % 2 else width + 1


def scorecard_color(score):
    # Same steps as the shields.io ossf-scorecard badge.
    if score >= 8:
        return GREEN
    if score >= 6:
        return YELLOWGREEN
    if score >= 4:
        return YELLOW
    return RED


def downloads_color(count):
    # Same steps as shields.io download counts.
    for floor, color in ((1000, BRIGHTGREEN), (100, GREEN), (10, YELLOWGREEN), (1, YELLOW)):
        if count >= floor:
            return color
    return RED


def badge(label, value, color):
    lw, vw = text_width(label) + 10, text_width(value) + 10
    width = lw + vw

    def text(x, s):
        tl = text_width(s) * 10
        return (
            f'<g aria-hidden="true" fill="#010101">'
            f'<text x="{x}" y="150" fill-opacity=".3" textLength="{tl}">{s}</text></g>'
            f'<text x="{x}" y="140" textLength="{tl}">{s}</text>'
        )

    return (
        f'<svg xmlns="http://www.w3.org/2000/svg" width="{width}" height="20" role="img" '
        f'aria-label="{label}: {value}"><title>{label}: {value}</title>'
        '<linearGradient id="s" x2="0" y2="100%"><stop offset="0" stop-color="#bbb" stop-opacity=".1"/>'
        '<stop offset="1" stop-opacity=".1"/></linearGradient>'
        f'<clipPath id="r"><rect width="{width}" height="20" rx="3"/></clipPath>'
        f'<g clip-path="url(#r)"><rect width="{lw}" height="20" fill="#555"/>'
        f'<rect x="{lw}" width="{vw}" height="20" fill="{color}"/>'
        f'<rect width="{width}" height="20" fill="url(#s)"/></g>'
        '<g fill="#fff" text-anchor="middle" font-family="Verdana,Geneva,DejaVu Sans,sans-serif" '
        'text-rendering="geometricPrecision" font-size="110"><g transform="scale(.1)">'
        f'{text(lw * 5 + 10, label)}{text(lw * 10 + vw * 5 - 10, value)}</g></g></svg>\n'
    )


def render(kind, raw):
    # float()/int() reject anything that is not a number, so API data cannot inject markup.
    if kind == "scorecard":
        score = float(raw)
        return badge("openssf scorecard", f"{score:.1f}", scorecard_color(score))
    if kind == "downloads":
        count = int(raw)
        return badge("downloads", str(count), downloads_color(count))
    raise SystemExit(f"unknown badge: {kind}")


def check():
    # Sizes and positions of the shields.io badges these replace (measured 2026-12-08).
    svg = render("downloads", "389")
    assert 'width="100"' in svg and 'x="69"' in svg and 'fill="#67ac09"' in svg, svg
    assert 'x="355"' in svg and 'x="835"' in svg, svg
    svg = render("scorecard", "7.8")
    assert 'width="136"' in svg and 'x="109"' in svg and 'fill="#95991a"' in svg, svg
    assert 'x="555"' in svg and 'x="1215"' in svg, svg
    for bad in ("<x>", "nan-ish"):
        try:
            render("scorecard", bad)
        except ValueError:
            continue
        raise AssertionError(f"accepted {bad!r}")
    print("ok")


if __name__ == "__main__":
    if sys.argv[1:] == ["--check"]:
        check()
    elif len(sys.argv) == 3:
        sys.stdout.write(render(sys.argv[1], sys.argv[2]))
    else:
        raise SystemExit(__doc__)
