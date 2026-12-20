#!/usr/bin/env python3
"""Checks that every theme the apps can be drawn in holds to the colour pairs.

scripts/make-theme.sh makes the themes (smaltino's own with each of its accents, and the known
colour schemes), light and dark, and writes every role of every one of them into
scripts/theme/themes.json. This reads that again, with its own sums, and checks each pair that
scripts/theme/pairs.json names: words on their grounds at 4.5:1 or more, an edge that stands
alone at 3:1 or more, a marked message's ground at 1.2:1 or more from the conversation's
(WCAG's contrast ratio), the accent on iOS's glass (glassAccent) at 4.5:1 or more on the
grey pairs.json's `glass` names, iOS's own white words (pairs.json's `white`) on the
accent under them (accentUnderWhite) at the ratio it names (4.6:1, WCAG's 4.5 and a tenth), and
the web's accent while hovered (hoverAccent) at the ratio pairs.json's `hover` names (4.55:1)
or more on each ground the accent's words hold on, with the hover's layer of the accent over
it (its share the web's --md-sys-state-hover). It also checks that the files made from the same
run say the same: each theme is in the web's theme.css, Android's Colors.kt and iOS's
Theme.swift, with its ground and accent. Exits 1 at the first theme that falls short.
"""

import json
import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
THEMES = ROOT / "scripts" / "theme" / "themes.json"
PAIRS = ROOT / "scripts" / "theme" / "pairs.json"


def luminance(hex_colour: str) -> float:
    def linear(channel: int) -> float:
        s = channel / 255
        return s / 12.92 if s <= 0.04045 else ((s + 0.055) / 1.055) ** 2.4

    r, g, b = (int(hex_colour[i : i + 2], 16) for i in (1, 3, 5))
    return 0.2126 * linear(r) + 0.7152 * linear(g) + 0.0722 * linear(b)


def contrast(one: str, other: str) -> float:
    light, dark = sorted((luminance(one), luminance(other)), reverse=True)
    return (light + 0.05) / (dark + 0.05)


def mix(one: str, other: str, share: float) -> str:
    """`share` of `one` and the rest of `other`, in sRGB, as CSS's color-mix(in srgb) has it."""
    channels = [
        round(min(255, max(0, int(one[i : i + 2], 16) * share + int(other[i : i + 2], 16) * (1 - share))))
        for i in (1, 3, 5)
    ]
    return "#" + "".join(f"{channel:02X}" for channel in channels)


def role(scheme: dict, name: str) -> str:
    if name.startswith("in."):
        return scheme["inChat"][name[3:]]
    return scheme["roles"][name]


def main() -> int:
    themes = json.loads(THEMES.read_text())
    pairs = json.loads(PAIRS.read_text())
    wanted = (
        [(fore, grounds, 4.5) for fore, grounds in pairs["text"]]
        + [(fore, grounds, 3.0) for fore, grounds in pairs["edge"]]
        + [(fore, grounds, 1.2) for fore, grounds in pairs["apart"]]
    )
    css = (ROOT / "web" / "src" / "theme.css").read_text().lower()
    kotlin = (ROOT / "android" / "app" / "src" / "main" / "kotlin" / "net" / "oele" / "smaltino" / "ui" / "Colors.kt").read_text()
    swift = (ROOT / "ios" / "Smaltino" / "Theme.swift").read_text()
    faults = []
    checked = 0
    # The web's hover: its layer's share is the web's own state layer's.
    hover = pairs["hover"]
    state = re.search(r"--md-sys-state-hover:\s*([\d.]+)%", (ROOT / "web" / "src" / "styles.css").read_text())
    if not state or abs(float(state.group(1)) / 100 - hover["share"]) > 1e-9:
        faults.append(f"pairs.json's hover share {hover['share']} is not styles.css's --md-sys-state-hover ({state.group(1) if state else 'none'}%)")
    hovered = list(dict.fromkeys(ground for fore, grounds in pairs["text"] if fore == "primary" for ground in grounds))
    for theme in themes:
        name = theme["palette"] + (f" {theme['accent']}" if theme["accent"] else "")
        variants = [variant for variant in ("light", "dark") if variant in theme]
        if "dark" not in variants:
            faults.append(f"{name}: has no dark")
        for variant in variants:
            scheme = theme[variant]
            for fore, grounds, least in wanted:
                for ground in grounds:
                    ratio = contrast(role(scheme, fore), role(scheme, ground))
                    checked += 1
                    if ratio < least:
                        faults.append(
                            f"{name} {variant}: {fore} {role(scheme, fore)} on {ground} {role(scheme, ground)} is {ratio:.2f}:1, under {least}"
                        )
            # The accent on iOS's glass, which the web and Android do not have (Theme.swift).
            glass, on_glass = pairs["glass"][variant], scheme["glassAccent"]
            checked += 1
            if contrast(on_glass, glass) < 4.5:
                faults.append(f"{name} {variant}: glassAccent {on_glass} on the glass {glass} is {contrast(on_glass, glass):.2f}:1, under 4.5")
            if f"0x{on_glass[1:].upper()}" not in swift:
                faults.append(f"{name} {variant}: its glassAccent {on_glass} is not in Theme.swift")
            # The accent under iOS's own white words, a chosen today in its calendar (Theme.swift).
            white, least, under = pairs["white"]["colour"], pairs["white"]["least"], scheme["accentUnderWhite"]
            checked += 1
            if contrast(white, under) < least:
                faults.append(f"{name} {variant}: white {white} on accentUnderWhite {under} is {contrast(white, under):.2f}:1, under {least}")
            if f"0x{under[1:].upper()}" not in swift:
                faults.append(f"{name} {variant}: its accentUnderWhite {under} is not in Theme.swift")
            # The accent's words while hovered on the web, on each ground of the accent's with the
            # hover's layer over it (theme.css's --hover-accent).
            on_hover = scheme["hoverAccent"]
            for ground in hovered:
                under = mix(role(scheme, hover["layer"]), role(scheme, ground), hover["share"])
                checked += 1
                if contrast(on_hover, under) < hover["least"]:
                    faults.append(
                        f"{name} {variant}: hoverAccent {on_hover} on {ground} under the hover {under} is {contrast(on_hover, under):.2f}:1, under {hover['least']}"
                    )
            if f"--hover-accent: {on_hover.lower()};" not in css:
                faults.append(f"{name} {variant}: its hoverAccent {on_hover} is not in theme.css")
            # Quiet words stay quieter than words, in the conversation too: moved to hold, they
            # must not have become the words' own colour.
            for where, roles in (("", scheme["roles"]), ("the conversation's ", scheme["inChat"])):
                if roles["onSurfaceVariant"].lower() == roles["onSurface"].lower():
                    faults.append(f"{name} {variant}: {where}quiet words are its words' colour, {roles['onSurface']}")
            surface, primary = scheme["roles"]["surface"], scheme["roles"]["primary"]
            if theme["palette"] != "smaltino" and f'data-palette="{theme["palette"]}"' not in css:
                faults.append(f"{name}: not in theme.css")
            if theme["accent"] and theme["accent"] != "gold" and f'data-accent="{theme["accent"]}"' not in css:
                faults.append(f"{name}: not in theme.css")
            if primary.lower() not in css:
                faults.append(f"{name} {variant}: its accent {primary} is not in theme.css")
            for made, said in (("Colors.kt", f"0xFF{surface[1:].upper()}"), ("Colors.kt", f"0xFF{primary[1:].upper()}")):
                if said not in kotlin:
                    faults.append(f"{name} {variant}: {said} is not in {made}")
            for said in (f"0x{surface[1:].upper()}", f"0x{primary[1:].upper()}"):
                if said not in swift:
                    faults.append(f"{name} {variant}: {said} is not in Theme.swift")
        if theme["palette"] != "smaltino" and not re.search(rf'"{re.escape(theme["palette"])}"', kotlin + swift):
            faults.append(f"{name}: not chosen by name in Colors.kt or Theme.swift")
    for fault in faults:
        print(fault, file=sys.stderr)
    print(f"themes: {len(themes)} themes, {checked} pairs, {len(faults)} faults")
    return 1 if faults else 0


if __name__ == "__main__":
    sys.exit(main())
