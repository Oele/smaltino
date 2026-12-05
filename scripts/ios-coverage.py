#!/usr/bin/env python3
"""Counts how far each client is, from the feature table.

`docs/FEATURES.md` has a row for every feature and a column for every client; each cell
starts with yes, no, partly or "does not apply". This counts them: per section and in all,
how many of the rows that apply to a client it has, a "partly" counting for half. The iOS
app is the youngest, and its figure is the one asked for: how far it is behind the web and
Android.

    scripts/ios-coverage.py              the figures, per section, for every client
    scripts/ios-coverage.py --missing    and the rows iOS still owes, by section
    scripts/ios-coverage.py --narrow     the Dutch room report, including totals and reasons
"""
import pathlib
import re
import sys

ROOT = pathlib.Path(__file__).resolve().parent.parent
WORTH = {"yes": 1.0, "partly": 0.5, "no": 0.0}


def table():
    """Read the status cells and the room notes attached to open features."""
    clients, rows, gaps, section = [], [], [], ""
    for line in (ROOT / "docs/FEATURES.md").read_text().splitlines():
        if not line.startswith("|"):
            continue
        cells = [cell.strip() for cell in line.strip().strip("|").split("|")]
        if cells[0] == "Feature":
            clients = cells[1:]
        elif set(cells[1]) <= set("-: ") and not any(cells[2:]) and cells[0].startswith("**"):
            section = cells[0].strip("*")
        elif not set("".join(cells)) <= set("-: "):
            answers = []
            for column, cell in enumerate(cells[1:]):
                answer = re.match(r"(yes|no|partly|does not apply)\b", cell)
                status = answer.group(1) if answer else ""
                answers.append(status)
                if status in ("no", "partly") and column < len(clients):
                    note = re.search(r"<!-- nl: (.+?) -->", cell)
                    if note:
                        reason = note.group(1)
                    else:
                        # Keep the source explanation available before a room note is added.
                        detail = cell[len(status):].lstrip(" :,.-")
                        reason = f"{cells[0]}. {detail or 'De reden is nog niet vastgelegd.'}"
                    label = "deels" if status == "partly" else "ontbreekt"
                    gaps.append(f"- {clients[column]} ({label}) — {reason}")
            rows.append((section, cells[0], answers))
    return clients, rows, gaps


def figure(answers):
    """What a client has and of how many, from its answers."""
    counted = [WORTH[answer] for answer in answers if answer in WORTH]
    return sum(counted), len(counted)


def shown(has, of):
    """'12.5 of 28 (45%)'."""
    return f"{has:g} of {of} ({round(100 * has / of) if of else 100}%)"


def main():
    clients, rows, gaps = table()
    if "iOS" not in clients:
        sys.exit("docs/FEATURES.md has no iOS column")
    unanswered = [feature for _, feature, answers in rows if len(answers) != len(clients) or "" in answers]
    if unanswered:
        sys.exit("rows that do not answer for every client:\n  " + "\n  ".join(unanswered))
    sections = list(dict.fromkeys(section for section, _, _ in rows))
    if "--narrow" in sys.argv[1:]:
        # For a device's screen (the room's code blocks wrap past ~33 characters): short
        # section names and the share alone, then the counts and reasons beneath.
        short = {"Signing in": "Inloggen", "Rooms and people": "Kamers", "Messages": "Berichten",
                 "Attention": "Meldingen", "Trust": "Vertrouwen", "Oneself": "Account"}
        width = max(len(short.get(section, section)) for section in [*sections, "Totaal"])
        widths = [max(len(client), 5) for client in clients]
        print(" " * width + "".join(f" {client:>{w}}" for client, w in zip(clients, widths)))
        totals = []
        for section in [*sections, None]:
            line = f"{short.get(section, section) if section else 'Totaal':<{width}}"
            for column, w in enumerate(widths):
                has, of = figure([answers[column] for at, _, answers in rows if section in (None, at)])
                percent = f"{100 * has / of if of else 100:.1f}".removesuffix(".0").replace(".", ",")
                line += " " + f"{percent}%".rjust(w)
                if section is None:
                    count = f"{has:g}".replace(".", ",")
                    totals.append(f"- {clients[column]} {count} van {of}")
            print(line)
        print("\nEen deels werkende functie telt voor een half. Alleen toepasselijke functies tellen mee.\n")
        print("\n".join(totals))
        print("\nNog niet overal\n")
        print("\n".join(gaps) if gaps else "Alle toepasselijke functies zijn op elk platform compleet.")
        return
    width = max(len(section) for section in [*sections, "In all"])
    print(" " * width + "".join(f"  {client:>19}" for client in clients))
    for section in [*sections, None]:
        line = f"{section or 'In all':<{width}}"
        for column in range(len(clients)):
            answers = [answers[column] for at, _, answers in rows if section in (None, at)]
            line += f"  {shown(*figure(answers)):>19}"
        print(line)
    if "--missing" in sys.argv[1:]:
        column = clients.index("iOS")
        for section in sections:
            owed = [(feature, answers[column]) for at, feature, answers in rows
                    if at == section and answers[column] in ("no", "partly")]
            print(f"\n{section}: {len(owed)} to go")
            for feature, answer in owed:
                short = feature if len(feature) <= 100 else feature[:97] + "..."
                print(f"  {'(partly) ' if answer == 'partly' else ''}{short}")


if __name__ == "__main__":
    main()
