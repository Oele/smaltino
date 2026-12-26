#!/usr/bin/env python3
"""Whether a minified Android build still has, under its own name, what native code finds by
name. R8 cannot see such a use: a class or method that a rule in android/app/minify.pro
(or in a library's own rules) does not keep is taken out or renamed, the build succeeds, and
the app stops where it is first looked for: at its start, in a call, at the first certificate.

    scripts/check-minified.py --classes LIST APK_OR_AAB...

LIST is a file with a path on each line: the jars and folders of the app's classes as they
were before R8. Gradle runs this at the end of every minified build (NativeNamesAreThere in
android/app/build.gradle.kts), so that one with something gone is never finished.

Nothing is listed by hand; what has to be there is read out of the build itself:

  bindings   the classes through which UniFFI's bindings talk to a library (the core's, and
             LiveKit's own), all that extend JNA's Structure or Callback: JNA goes over a
             structure's fields, in the order its annotation has, and a callback's method;
  lookups    the classes that a native library in the package names (as "com/sun/jna/Pointer"
             or "livekit.org.webrtc.JniHelper") and that the app had, with their fields and
             methods whose name and type the library holds as well; of a library that marks
             what it calls (WebRTC's @CalledByNative), the marked ones;
  natives    the other way around: every native method in the package has the class and the
             name it was written with, by which its function in the library is found.

And whether every class may still be made: R8 gives classes other packages, and one that
extends or implements a class that only its old package may see stops the app where it is
first used (December 2026, in the build that the tests run against, at its start).

It says what is missing, where it was looked up from, and ends with 1.
"""

from __future__ import annotations

import argparse
import re
import struct
import sys
import zipfile
from pathlib import Path

PUBLIC, STATIC, NATIVE = 0x0001, 0x0008, 0x0100
JNA = "com/sun/jna/"
NONE = 0xFFFFFFFF
# What of JNA a class of the bindings can be.
KINDS = {JNA + "Structure", JNA + "Structure$ByValue", JNA + "Structure$ByReference", JNA + "Callback"}


class Class:
    """A class: what it extends and implements, its members as (name, type) with what each is
    marked with, its native methods, and which members are static. `annotations` are those on
    the class itself."""

    def __init__(self, name: str):
        self.name = name
        self.above: list[str] = []
        self.fields: dict[tuple[str, str], set[str]] = {}
        self.methods: dict[tuple[str, str], set[str]] = {}
        self.natives: set[str] = set()
        self.statics: set[tuple[str, str]] = set()
        self.annotations: set[str] = set()


def class_file(data: bytes) -> Class:
    """A .class file: the names in it, its fields, methods and annotations (JVM spec, chapter 4)."""
    count = struct.unpack_from(">H", data, 8)[0]
    at, pool, index = 10, [None] * count, 1
    while index < count:
        tag = data[at]
        if tag == 1:
            size = struct.unpack_from(">H", data, at + 1)[0]
            pool[index] = data[at + 3 : at + 3 + size].decode("utf-8", "replace")
            at += 3 + size
        elif tag in (7, 8, 16, 19, 20):
            pool[index] = struct.unpack_from(">H", data, at + 1)[0]
            at += 3
        elif tag == 15:
            at += 4
        elif tag in (5, 6):
            at += 9
            index += 1
        else:
            at += 5
        index += 1

    def short() -> int:
        nonlocal at
        at += 2
        return struct.unpack_from(">H", data, at - 2)[0]

    def value(at: int) -> int:
        """Where an annotation's value that begins here ends."""
        tag = chr(data[at])
        if tag == "e":
            return at + 5
        if tag == "@":
            return annotation(at + 1)[1]
        if tag == "[":
            many, at = struct.unpack_from(">H", data, at + 1)[0], at + 3
            for _ in range(many):
                at = value(at)
            return at
        return at + 3

    def annotation(at: int) -> tuple[str, int]:
        kind, pairs = struct.unpack_from(">HH", data, at)
        at += 4
        for _ in range(pairs):
            at = value(at + 2)
        return pool[kind][1:-1], at

    def attributes() -> set[str]:
        nonlocal at
        found = set()
        for _ in range(short()):
            name, size = pool[short()], struct.unpack_from(">I", data, at)[0]
            at += 4
            if name in ("RuntimeVisibleAnnotations", "RuntimeInvisibleAnnotations"):
                here = at + 2
                for _ in range(struct.unpack_from(">H", data, at)[0]):
                    kind, here = annotation(here)
                    found.add(kind)
            at += size
        return found

    short()
    made = Class(pool[pool[short()]])
    parent = short()
    made.above = [pool[pool[parent]]] if parent else []
    made.above += [pool[pool[short()]] for _ in range(short())]
    for members in (made.fields, made.methods):
        for _ in range(short()):
            access, name, kind = short(), pool[short()], pool[short()]
            members[name, kind] = attributes()
            if access & STATIC:
                made.statics.add((name, kind))
            if access & NATIVE and members is made.methods:
                made.natives.add(name)
    made.annotations = attributes()
    return made


class Dex:
    """A classes*.dex: its classes by name, each read when it is asked for."""

    def __init__(self, data: bytes):
        self.data = data
        sizes = struct.unpack_from("<14I", data, 56)
        self.string_ids, self.type_ids, self.proto_ids = sizes[1], sizes[3], sizes[5]
        self.field_ids, self.method_ids = sizes[7], sizes[9]
        self.where = {}
        for index in range(sizes[10]):
            definition = struct.unpack_from("<8I", data, sizes[11] + 32 * index)
            self.where[self.type(definition[0])[1:-1]] = definition

    def above(self, name: str) -> list[str]:
        """What a class extends and implements."""
        parent, interfaces = self.where[name][2:4]
        return [kind[1:-1] for kind in ([self.type(parent)] if parent != NONE else []) + self.types(interfaces)]

    def number(self, at: int) -> tuple[int, int]:
        """An unsigned LEB128, and where it ends."""
        value = shift = 0
        while True:
            byte = self.data[at]
            at += 1
            value |= (byte & 0x7F) << shift
            shift += 7
            if byte < 0x80:
                return value, at

    def string(self, index: int) -> str:
        at = struct.unpack_from("<I", self.data, self.string_ids + 4 * index)[0]
        at = self.number(at)[1]
        return self.data[at : self.data.index(0, at)].decode("utf-8", "replace")

    def type(self, index: int) -> str:
        return self.string(struct.unpack_from("<I", self.data, self.type_ids + 4 * index)[0])

    def types(self, at: int) -> list[str]:
        if not at:
            return []
        count = struct.unpack_from("<I", self.data, at)[0]
        return [self.type(kind) for kind in struct.unpack_from(f"<{count}H", self.data, at + 4)]

    def members(self, name: str) -> tuple[list, list]:
        """A class's fields and methods as (index, access)."""
        at = self.where[name][6]
        if not at:
            return [], []
        counts = []
        for _ in range(4):
            count, at = self.number(at)
            counts.append(count)
        lists: list[list[tuple[int, int]]] = []
        for kind, count in enumerate(counts):
            index, found = 0, []
            for _ in range(count):
                step, at = self.number(at)
                access, at = self.number(at)
                if kind > 1:
                    at = self.number(at)[1]
                index += step
                found.append((index, access))
            lists.append(found)
        return lists[0] + lists[1], lists[2] + lists[3]

    def method_name(self, index: int) -> str:
        return self.string(struct.unpack_from("<HHI", self.data, self.method_ids + 8 * index)[2])

    def read(self, name: str) -> Class:
        made = Class(name)
        fields, methods = self.members(name)
        for index, _ in fields:
            _, kind, called = struct.unpack_from("<HHI", self.data, self.field_ids + 8 * index)
            made.fields[self.string(called), self.type(kind)] = set()
        for index, access in methods:
            _, proto, called = struct.unpack_from("<HHI", self.data, self.method_ids + 8 * index)
            _, returns, takes = struct.unpack_from("<III", self.data, self.proto_ids + 12 * proto)
            made.methods[self.string(called), f"({''.join(self.types(takes))}){self.type(returns)}"] = set()
            if access & NATIVE:
                made.natives.add(self.string(called))
        directory = self.where[name][5]
        marks = struct.unpack_from("<I", self.data, directory)[0] if directory else 0
        if marks:
            count = struct.unpack_from("<I", self.data, marks)[0]
            for at in struct.unpack_from(f"<{count}I", self.data, marks + 4):
                made.annotations.add(self.type(self.number(at + 1)[0])[1:-1])
        return made


class Library:
    """A native library: the class names in it, and whether it holds a word or a type."""

    def __init__(self, name: str, data: bytes):
        self.name, self.data = name, texts(data)
        # "com/sun/jna/Pointer", also in a type ("(Lcom/sun/jna/Pointer;)V"); or with dots.
        self.paths = {
            word.decode().replace(".", "/")
            for word in re.findall(rb"(?:(?<=L)|(?<![\w$./]))[a-z][\w$]*(?:/[\w$]+)+|(?<![\w$./])[a-z][\w$]*(?:\.[\w$]+)+", self.data)
        }
        self.words = set(re.findall(rb"[\w$<>]+", self.data))

    def says(self, word: str) -> bool:
        return word.encode() in self.words

    def types(self, kind: str) -> bool:
        return kind.encode() in self.data


def texts(data: bytes) -> bytes:
    """The parts of a library (ELF, 64 bits) where its words are: what is loaded and is neither
    code nor one of the big tables of addresses. A library is mostly those."""
    if data[:5] != b"\x7fELF\2":
        return data
    at = struct.unpack_from("<Q", data, 40)[0]
    size, count, strings = struct.unpack_from("<HHH", data, 58)
    sections = [struct.unpack_from("<IIQQQQ", data, at + size * index) for index in range(count)]
    if not sections:
        return data
    named = sections[strings][4]
    parts = []
    for name, kind, flags, _, offset, length in sections:
        called = data[named + name : data.index(0, named + name)]
        # (Loaded, not code, and with bytes of its own.)
        if flags & 2 and not flags & 4 and kind != 8 and not called.startswith((b".rela", b".eh_frame", b".gcc_except", b".gnu", b".hash")):
            parts.append(data[offset : offset + length])
    return b"\0".join(parts)


def before(paths: list[Path]) -> tuple[dict[str, tuple], set[str]]:
    """The app's classes before R8: each name with where it is; and those that mention JNA."""
    found: dict[str, tuple] = {}
    mention = set()
    for path in paths:
        if path.is_dir():
            files = [(str(file.relative_to(path)), None, file) for file in path.rglob("*.class")]
        else:
            archive = zipfile.ZipFile(path)
            files = [(name, archive, name) for name in archive.namelist() if name.endswith(".class")]
        for name, archive, where in files:
            name = name.removesuffix(".class")
            found.setdefault(name, (archive, where))
            if JNA.encode() in read(found[name]):
                mention.add(name)
    return found, mention


def read(where: tuple) -> bytes:
    archive, name = where
    return archive.read(name) if archive else name.read_bytes()


def look(package: Path, classes: dict[str, tuple], mention: set[str]) -> tuple[list[str], list[str], str]:
    """What is missing in one APK or bundle, what may not be extended, and what was looked at."""
    archive = zipfile.ZipFile(package)
    names = archive.namelist()
    dexes = [Dex(archive.read(n)) for n in names if re.fullmatch(r"(base/dex/)?classes\d*\.dex", n)]
    folders = sorted({n.rsplit("/", 1)[0] for n in names if re.fullmatch(r"(base/)?lib/[^/]+/lib[^/]+\.so", n)})
    if not dexes or not folders:
        sys.exit(f"check-minified: {package} has no classes or no native libraries: not an app of ours")
    # (The same libraries for each processor: one says it for all.)
    libraries = [Library(n.rsplit("/", 1)[1], archive.read(n)) for n in names if n.startswith(folders[0] + "/")]
    there = {name: dex for dex in dexes for name in dex.where}
    kept: dict[str, Class] = {}
    known: dict[str, Class] = {}

    def original(name: str) -> Class:
        if name not in known:
            known[name] = class_file(read(classes[name]))
        return known[name]

    def now(name: str) -> Class:
        if name not in kept:
            kept[name] = there[name].read(name)
        return kept[name]

    missing: dict[str, str] = {}

    def member(owner: str, kind: str, name: str, type: str, who: str):
        if (name, type) not in getattr(now(owner), kind):
            missing.setdefault(f"{owner.replace('/', '.')}: {name} {type}", who)

    # The bindings: what extends JNA's classes, by its own parents' word too.
    def kinds(name: str) -> set[str]:
        above = set()
        for parent in original(name).above:
            above |= {parent} & KINDS
            if parent in mention and not parent.startswith(JNA):
                above |= kinds(parent)
        return above

    bindings = [name for name in mention if not name.startswith(JNA) and kinds(name)]
    for name in sorted(bindings):
        structure = JNA + "Callback" not in kinds(name)
        if name not in there:
            missing[name.replace("/", ".")] = "JNA, for a library's bindings"
            continue
        was = original(name)
        # (JNA passes over what is static: a companion, or the body of a callback that the Kotlin
        # compiler put beside it.)
        for field, type in was.fields.keys() - was.statics if structure else ():
            member(name, "fields", field, type, "JNA, as a structure's field")
        for method, type in was.methods.keys() - was.statics:
            # Of a structure only how it is made; of a callback its method.
            if method == "<init>" if structure else not method.startswith("<"):
                member(name, "methods", method, type, "JNA, as it makes a structure" if structure else "JNA, as a callback")
        order = JNA + "Structure$FieldOrder"
        if order in was.annotations and order not in now(name).annotations:
            missing[f"{name.replace('/', '.')}: @Structure.FieldOrder"] = "JNA, for the order of a structure's fields"

    # What the libraries look up.
    looked = 0
    for library in libraries:
        members = []
        for name in sorted(library.paths & classes.keys()):
            looked += 1
            if name not in there:
                missing.setdefault(name.replace("/", "."), library.name)
                continue
            was = original(name)
            members += [(name, "fields", *m, marks) for m, marks in was.fields.items()]
            members += [(name, "methods", *m, marks) for m, marks in was.methods.items() if m[0] not in was.natives]
        marked = [m for m in members if any(mark.rsplit("/", 1)[-1].startswith("CalledByNative") for mark in m[4])]
        for name, kind, called, type, _ in marked or members:
            if marked or library.says(called) and library.types(type):
                member(name, kind, called, type, library.name)

    # And what Kotlin and Java call in them, which is found by the name it had.
    natives = 0
    for name, dex in there.items():
        for index, access in dex.members(name)[1]:
            if access & NATIVE:
                natives += 1
                method = dex.method_name(index)
                if name not in classes or method not in original(name).natives:
                    missing[f"{name.replace('/', '.')}: native {method}"] = "not the name its function has in the library"

    # And what each class extends: public, or of its own package.
    unreachable = []
    for name, dex in there.items():
        for parent in dex.above(name):
            if parent in there and not there[parent].where[parent][1] & PUBLIC and parent.rpartition("/")[0] != name.rpartition("/")[0]:
                unreachable.append(f"{parent.replace('/', '.')}   (that {name.replace('/', '.')} extends)")

    if not looked or not bindings or not natives:
        sys.exit(f"check-minified: nothing to look for in {package} ({len(bindings)} bindings, {looked} lookups, {natives} native methods): it is not read as it is written")
    said = f"{package.name}: {len(bindings)} classes of the bindings, {looked} looked up by libraries, {natives} native methods: all there"
    return [f"{what}   ({who})" for what, who in sorted(missing.items())], sorted(unreachable), said


def tell(lines: list[str]):
    for line in lines[:40]:
        print(f"  {line}")
    if len(lines) > 40:
        print(f"  … and {len(lines) - 40} more")


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    parser.add_argument("--classes", type=Path, required=True, metavar="LIST")
    parser.add_argument("packages", type=Path, nargs="+", metavar="APK_OR_AAB")
    arguments = parser.parse_args()
    classes, mention = before([Path(line) for line in arguments.classes.read_text().splitlines() if line])
    ended = 0
    for package in arguments.packages:
        missing, unreachable, said = look(package, classes, mention)
        if not missing and not unreachable:
            print(said)
            continue
        ended = 1
        if missing:
            print(f"{package.name}: R8 took out or renamed what native code finds by name. The app would stop where it is looked for.")
            print("Keep it with a rule in android/app/minify.pro:")
            tell(missing)
        if unreachable:
            print(f"{package.name}: R8 moved a class away from one that only its old package may see. The app would stop where it is first used.")
            print("Whatever rule keeps these is to say -keep,allowaccessmodification:")
            tell(unreachable)
    return ended


if __name__ == "__main__":
    sys.exit(main())
