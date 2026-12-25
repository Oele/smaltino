#!/usr/bin/env python3
"""Holds the line on spacing and corner radii that are off the design system's scale, and
on iOS's system colours and text styles where the theme's roles are to be.

The scale (web/src/tokens.css, and the same names in the Android and iOS apps):
  spacing  0, 2, 4, 8, 12, 16, 24, 32, 48
  radii    0, 4, 8, 12, 16, 28, and full (a pill or a circle)
A size written as a literal that is not on it is counted, per source file, on all three
platforms, and compared with scripts/design-baseline.json: a file that has more of them
than the baseline says fails the check (the literals of such a file are listed, to find
the new one among them). Fewer is fine, and said: `--update` writes the counts as they are
now into the baseline, which holds the gain. `--show FILE` lists one file's literals.

What is counted, by a quick look at the text rather than a parse (a heuristic: it counts
what is written, which is what a reviewer reads):
  web      in web/src/**/*.css: lengths in px, rem or em (rem and em at 16 px) in padding,
           margin and gap declarations and in border radii; 50% is a full radius, other
           percentages and units are not sizes of the scale and are passed over. In
           web/src/**/*.tsx: the same properties in `style={{ … }}` (a number is px).
  Android  in android/app/src/{main,website,play}/**/*.kt: `N.dp` inside padding(…), absolutePadding(…),
           PaddingValues(…), spacedBy(…) and Spacer(…); and inside RoundedCornerShape(…),
           where a bare number or `percent = N` is a percentage (50 is full).
  iOS      in ios/Smaltino/**/*.swift: numbers inside .padding(…), and after `spacing:` and
           `Spacer(minLength:`; after `cornerRadius:`, in .cornerRadius(…) and after the
           corner arguments of UnevenRoundedRectangle. A number beside * or / is a factor,
           not a size, and is passed over.
And on iOS, as a count of its own beside those (design step 9), in the same baseline:
  colour   iOS's system colours: `.primary`, `.secondary`, `.tertiary`, `.red`, `.green` and
           the other named ones (as a style, or `Color.…`), `Color(.…)` (`Color(uiColor: .…)`)
           and `UIColor.system…`, `.label` and the like: where the theme's roles
           (Theme.swift) or the conversation's (`InChat`, Palette.swift) are to be; and
           iOS's own bordered button, `.buttonStyle(.bordered)`, which tints its ground with
           the accent over what lies under it: where `.borderedPrimary` (Buttons.swift) is to
           be, the accent on a ground the theme holds it to; and iOS's own filled button,
           `.buttonStyle(.borderedProminent)`, which writes in white whatever the accent
           (1.7:1 on the dark theme's): where `.filledPrimary` is to be, unless its label
           takes a role of the theme's itself, in the lines before.
  type     iOS's text styles in `.font(…)` (`.body`, `.caption`, `.title3`, …, also
           in `.system(…)`), and a size of its own there (`.system(size:)`, `.custom(…)`):
           where Material's type roles (Typefaces.swift, `.bodyLarge` …) are to be.
  Theme.swift, Palette.swift and Typefaces.swift, which define them, are not counted; nor
  are comments, nor white, black and clear (on pictures, video, the viewer: content, not
  the theme). What is kept on purpose (drawings sized by a style, iOS's red on a call's
  hang-up, …) stays in the baseline.
Of sizes, not counted: a token (var(--space-m), Spacing.m, …) or any other name, the point;
so the conversation's own measures (its picture, gutter, halo, …), which are named alike on
all three (the custom properties on `.messages` in styles.css, the measures in Room.kt,
MessageMeasure in MessageLook.swift) and kept as they are on purpose, are not counted; nor
is what defines a name (a custom property, a `val`, a `static let`). A negative size is
counted as its size.
"""

import json
import re
import subprocess
import sys
from collections import Counter
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
BASELINE = ROOT / "scripts" / "design-baseline.json"
SPACING = {0, 2, 4, 8, 12, 16, 24, 32, 48}
RADII = {0, 4, 8, 12, 16, 28}
# A radius this large (in px) is a pill: it is "full", however it is written.
FULL = 999


def on_scale(kind: str, px: float) -> bool:
    px = abs(px)
    if kind == "radius" and px >= FULL:
        return True
    return any(abs(px - step) < 0.01 for step in (SPACING if kind == "spacing" else RADII))


# ── Web ────────────────────────────────────────────────────────────────────────────────

CSS_SPACING = re.compile(r"(padding|margin)(-(top|right|bottom|left|block|inline)(-(start|end))?)?|gap|row-gap|column-gap")
CSS_RADIUS = re.compile(r"border(-(top|bottom|start|end)-(left|right|start|end))?-radius")
LENGTH = re.compile(r"(?<![\w.#-])(-?(?:\d+\.?\d*|\.\d+))(px|rem|em|%)?(?![\w%(])")


def without_vars(value: str) -> str:
    """The value with every var(…) taken out: a name is not a literal, nor is its fallback."""
    out, depth, i = [], 0, 0
    while i < len(value):
        if depth == 0 and value.startswith("var(", i):
            depth, i = 1, i + 4
            continue
        if depth:
            depth += {"(": 1, ")": -1}.get(value[i], 0)
        else:
            out.append(value[i])
        i += 1
    return "".join(out)


def css_lengths(kind: str, value: str):
    """The sizes written in a value, in px, with where in the value each is."""
    for m in LENGTH.finditer(without_vars(value)):
        number, unit = float(m.group(1)), m.group(2)
        if unit == "%":
            if kind == "radius":
                yield (FULL if abs(number) == 50 else number + 0.5), m.group(0)
        elif unit in ("rem", "em"):
            yield number * 16, m.group(0)
        elif unit == "px" or number == 0:
            yield number, m.group(0)


def css(text: str):
    """(kind, line, literal) for each off-scale literal of a style sheet."""
    # Comments out, with their lines kept.
    text = re.sub(r"/\*.*?\*/", lambda m: re.sub(r"[^\n]", " ", m.group(0)), text, flags=re.S)
    for body in re.finditer(r"\{([^{}]*)\}", text):
        for decl in re.finditer(r"(?<![\w-])([a-z-]+)\s*:\s*([^;]+)", body.group(1)):
            prop = decl.group(1)
            kind = "spacing" if CSS_SPACING.fullmatch(prop) else "radius" if CSS_RADIUS.fullmatch(prop) else None
            if not kind:
                continue
            line = text.count("\n", 0, body.start(1) + decl.start()) + 1
            for px, literal in css_lengths(kind, decl.group(2)):
                if not on_scale(kind, px):
                    yield kind, line, f"{prop}: {literal}"


TSX_SPACING = re.compile(r"(padding|margin)(Top|Right|Bottom|Left|Block|Inline)?(Start|End)?|gap|rowGap|columnGap")
TSX_RADIUS = re.compile(r"border(Top|Bottom|Start|End)?(Left|Right|Start|End)?Radius")


def tsx(text: str):
    for style in re.finditer(r"style=\{\{(.*?)\}\}", text, re.S):
        for prop in re.finditer(r"\b(\w+)\s*:\s*(\"[^\"]*\"|'[^']*'|`[^`]*`|-?\d*\.?\d+)", style.group(1)):
            name, value = prop.group(1), prop.group(2)
            kind = "spacing" if TSX_SPACING.fullmatch(name) else "radius" if TSX_RADIUS.fullmatch(name) else None
            if not kind:
                continue
            line = text.count("\n", 0, style.start(1) + prop.start()) + 1
            lengths = [(float(value), value)] if value[0] not in "\"'`" else list(css_lengths(kind, value[1:-1]))
            for px, literal in lengths:
                if not on_scale(kind, px):
                    yield kind, line, f"{name}: {literal}"


# ── Android and iOS ────────────────────────────────────────────────────────────────────


def arguments(text: str, opening: int) -> tuple[int, str]:
    """What stands between the parenthesis at `opening` and the one that closes it."""
    depth = 0
    for i in range(opening, len(text)):
        depth += {"(": 1, ")": -1}.get(text[i], 0)
        if depth == 0:
            return opening + 1, text[opening + 1 : i]
    return opening + 1, text[opening + 1 :]


def calls(text: str, names: str):
    """(name, offset, arguments) of each call of one of `names` (a regular expression)."""
    for m in re.finditer(rf"\b({names})\(", text):
        yield (m.group(1), *arguments(text, m.end() - 1))


KOTLIN_SPACING = r"padding|absolutePadding|PaddingValues|spacedBy|Spacer"
DP = re.compile(r"(?<![\w.])(\d+(?:\.\d+)?)\.dp\b")


def kotlin(text: str):
    for kind, names in (("spacing", KOTLIN_SPACING), ("radius", r"RoundedCornerShape")):
        for call, start, args in calls(text, names):
            sizes = [(float(m.group(1)), m.start(), m.group(0)) for m in DP.finditer(args)]
            if kind == "radius" and not sizes:
                # A percentage: RoundedCornerShape(50), RoundedCornerShape(percent = 50).
                percent = re.fullmatch(r"\s*(?:percent\s*=\s*)?(\d+)\s*", args)
                if percent:
                    share = int(percent.group(1))
                    sizes = [(FULL if share == 50 else share + 0.5, 0, f"{share}%")]
            for px, at, literal in sizes:
                if not on_scale(kind, px):
                    yield kind, text.count("\n", 0, start + at) + 1, f"{call}: {literal}"


# A number that is a size, not a factor beside * or /, nor part of a name.
SWIFT_NUMBER = re.compile(r"(?<![\w.*/])(?<![*/] )(-?\d+(?:\.\d+)?)(?![\w.])(?!\s*[*/])")
SWIFT_AFTER = {
    "spacing": re.compile(r"\b(?:spacing|Spacer\(minLength)\s*:\s*(-?\d+(?:\.\d+)?)(?![\w.])(?!\s*[*/])"),
    "radius": re.compile(r"\b(?:cornerRadius|(?:top|bottom)(?:Leading|Trailing)Radius)\s*[:(]\s*(-?\d+(?:\.\d+)?)(?![\w.])(?!\s*[*/])"),
}


def swift(text: str):
    for _, start, args in calls(text, r"padding"):
        for m in SWIFT_NUMBER.finditer(args):
            if not on_scale("spacing", float(m.group(1))):
                yield "spacing", text.count("\n", 0, start + m.start()) + 1, f"padding: {m.group(1)}"
    for kind, pattern in SWIFT_AFTER.items():
        for m in pattern.finditer(text):
            if not on_scale(kind, float(m.group(1))):
                yield kind, text.count("\n", 0, m.start()) + 1, m.group(0)


# What defines the roles is not counted.
ROLE_FILES = {"Theme.swift", "Palette.swift", "Typefaces.swift"}
NAMED = "primary|secondary|tertiary|quaternary|quinary|red|green|blue|orange|yellow|gray|pink|purple|mint|teal|cyan|indigo|brown"
SWIFT_COLOUR = re.compile(
    # (Not a tone of our own: a SectionHeader's `tone: .primary`.)
    rf"(?:\b(?:Color|HierarchicalShapeStyle)|(?<![\w)\]?!])(?<!tone: )(?<!tone:))\.(?:{NAMED})\b"
    r"|\bColor\(\s*(?:uiColor:\s*)?\.(?!sRGB|displayP3|clear\b|white\b|black\b)\w+"
    r"|\bUIColor\.(?:system\w+|\w*System(?:Grouped)?(?:Background|Fill)|(?:secondary|tertiary|quaternary)?[lL]abel|(?:opaque)?[sS]eparator|link|placeholderText|lightText|darkText)\b"
)
# iOS's own bordered button: its ground the accent, faint, over what lies under it.
SWIFT_BORDERED = re.compile(r"\.buttonStyle\(\s*\.bordered\s*\)")
# iOS's own filled button: white on the accent, unless its label has a role of its own.
SWIFT_FILLED = re.compile(r"\.buttonStyle\(\s*\.borderedProminent\s*\)")
LABEL_ROLE = re.compile(r"\.foregroundStyle\([^\n]*\bTheme\.")
TEXT_STYLE = re.compile(
    r"(?:\bFont|(?<![\w)\]?!]))\.(?:largeTitle|title|title2|title3|headline|subheadline|body|callout|footnote|caption|caption2)\b"
    r"|\.system\(\s*size:|\.custom\("
)


def without_comments(text: str) -> str:
    """Swift with its comments blanked out, line by line where they stand (what is in a
    string's quotes kept): a comment that names `.secondary` is no use of it."""
    out, i, quoted, block = [], 0, False, 0
    while i < len(text):
        two = text[i : i + 2]
        if block:
            if two == "*/":
                block, i = block - 1, i + 2
                out.append("  ")
                continue
            out.append("\n" if text[i] == "\n" else " ")
            i += 1
            continue
        if quoted:
            if text[i] == "\\":
                out.append(two)
                i += 2
                continue
            quoted = text[i] != '"' and text[i] != "\n"
        elif two == "//":
            end = text.find("\n", i)
            end = len(text) if end < 0 else end
            out.append(" " * (end - i))
            i = end
            continue
        elif two == "/*":
            block, i = 1, i + 2
            out.append("  ")
            continue
        elif text[i] == '"':
            quoted = True
        out.append(text[i])
        i += 1
    return "".join(out)


def swift_roles(text: str):
    """iOS's system colours, and its text styles in `.font(…)`, where the roles are to be."""
    text = without_comments(text)
    for m in SWIFT_COLOUR.finditer(text):
        yield "colour", text.count("\n", 0, m.start()) + 1, m.group(0).lstrip("(")
    for m in SWIFT_BORDERED.finditer(text):
        yield "colour", text.count("\n", 0, m.start()) + 1, ".buttonStyle(.bordered)"
    for m in SWIFT_FILLED.finditer(text):
        before = "\n".join(text[: m.start()].split("\n")[-9:])
        if not LABEL_ROLE.search(before):
            yield "colour", text.count("\n", 0, m.start()) + 1, ".buttonStyle(.borderedProminent)"
    for _, start, args in calls(text, r"font"):
        for m in TEXT_STYLE.finditer(args):
            yield "type", text.count("\n", 0, start + m.start()) + 1, f"font: {m.group(0)}"


def swift_all(text: str):
    yield from swift(text)
    yield from swift_roles(text)


# ── The check ──────────────────────────────────────────────────────────────────────────


def sources():
    """Each source file with the way it is read."""
    web = ROOT / "web" / "src"
    yield from ((path, css) for path in sorted(web.rglob("*.css")))
    yield from ((path, tsx) for path in sorted(web.rglob("*.tsx")))
    # The app's own code: what both builds share (main) and what each has alone (website, play).
    for folder in ("main", "website", "play"):
        yield from ((path, kotlin) for path in sorted((ROOT / "android" / "app" / "src" / folder).rglob("*.kt")))
    for path in sorted((ROOT / "ios" / "Smaltino").rglob("*.swift")):
        yield path, swift if path.name in ROLE_FILES else swift_all


def found() -> dict[str, list[tuple[str, int, str]]]:
    """The off-scale literals of every file that has any, by its path in the repository."""
    out = {}
    for path, read in sources():
        literals = sorted(read(path.read_text()), key=lambda f: f[1])
        if literals:
            out[str(path.relative_to(ROOT))] = literals
    return out


def added(name: str, literals: list[tuple[int, str]], kind: str) -> list[tuple[int, str]]:
    """Of a file's literals, those its last commit does not have as often (all of them
    where that cannot be told): where the new one is to be found."""
    reader = dict((str(path.relative_to(ROOT)), read) for path, read in sources()).get(name)
    shown = subprocess.run(["git", "-C", str(ROOT), "show", f"HEAD:{name}"], capture_output=True, text=True)
    if reader is None or shown.returncode != 0:
        return literals
    before = Counter(literal for k, _, literal in reader(shown.stdout) if k == kind)
    out = []
    for line, literal in literals:
        if before[literal] > 0:
            before[literal] -= 1
        else:
            out.append((line, literal))
    return out or literals


KINDS = ("spacing", "radius", "colour", "type")
# What a kind counts, as said of a rise, and what to use instead.
SAID = {
    "spacing": ("spacing literals off the scale", "a token (web/src/tokens.css; the same names on Android and iOS) or a size on the scale"),
    "radius": ("radius literals off the scale", "a token (web/src/tokens.css; the same names on Android and iOS) or a size on the scale"),
    "colour": ("of iOS's system colours", "the theme's role (Theme.swift), the conversation's (InChat, Palette.swift) or Palette's own; for a bordered button `.borderedPrimary`, for a filled one `.filledPrimary` (Buttons.swift)"),
    "type": ("of iOS's text styles or sizes in .font(…)", "Material's type role (Typefaces.swift: .bodyLarge, .labelSmall, …)"),
}


def counts(literals: list[tuple[str, int, str]]) -> dict[str, int]:
    return {kind: n for kind in KINDS if (n := sum(1 for f in literals if f[0] == kind))}


def summary(current: dict[str, dict[str, int]]) -> str:
    total = {kind: sum(c.get(kind, 0) for c in current.values()) for kind in KINDS}
    return (f"{total['spacing'] + total['radius']} off-scale literals, and on iOS {total['colour']} system colours"
            f" and {total['type']} text styles outside the roles, in {len(current)} files")


def main() -> int:
    now = found()
    if "--show" in sys.argv:
        for name in sys.argv[sys.argv.index("--show") + 1 :]:
            for kind, line, literal in now.get(name, []):
                print(f"{name}:{line}: {kind} {literal}")
        return 0
    current = {name: counts(literals) for name, literals in now.items()}
    if "--update" in sys.argv:
        BASELINE.write_text(json.dumps(current, indent=1, sort_keys=True) + "\n")
        print(f"design: baseline written, {summary(current)}")
        return 0
    baseline = json.loads(BASELINE.read_text()) if BASELINE.exists() else {}
    rose, fell = [], 0
    for name in sorted(set(current) | set(baseline)):
        for kind in KINDS:
            was, is_ = baseline.get(name, {}).get(kind, 0), current.get(name, {}).get(kind, 0)
            if is_ > was:
                rose.append((name, kind, was, is_))
            fell += is_ < was
    for name, kind, was, is_ in rose:
        print(f"{name}: {is_} {SAID[kind][0]}, where the baseline has {was}; not in its last commit:", file=sys.stderr)
        for line, literal in added(name, [(line, literal) for k, line, literal in now[name] if k == kind], kind):
            print(f"  {name}:{line}: {literal}", file=sys.stderr)
    for kind in dict.fromkeys(kind for _, kind, _, _ in rose):
        print(f"Instead {SAID[kind][0]}: {SAID[kind][1]}.", file=sys.stderr)
    note = f"; {fell} below the baseline (scripts/check-design.py --update keeps that)" if fell else ""
    print(f"design: {summary(current)}, {len(rose)} rises{note}")
    return 1 if rose else 0


if __name__ == "__main__":
    sys.exit(main())
