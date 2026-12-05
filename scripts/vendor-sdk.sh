#!/usr/bin/env bash
# The Matrix Rust SDK lives in vendor/, as published, with our few changes kept as diffs
# beside it (vendor/README.md says which, why, and when each can go).
#
#   scripts/vendor-sdk.sh VERSION   move vendor/ to release VERSION of the SDK: copy that
#                                   version's crates from crates.io over vendor/, and the
#                                   ruma-client-api it uses; apply each vendor/NAME.patch;
#                                   raise the versions our manifests ask for; say which
#                                   patches did not apply
#   scripts/vendor-sdk.sh diff      make each vendor/NAME.patch anew from what vendor/NAME has
#                                   that the published crate of the same version has not
#
# A copy is the crate as published, checked against the checksum crates.io's index gives,
# without its tests, benches, examples, changelog fragments and cargo's own files, and with
# its manifest's [[test]], [[bench]] and [[example]] sections taken out. Nothing else.
#
# Moving refuses to start while vendor/ or a manifest has changes that are not committed:
# it overwrites them. After it: build, mend what did not apply (in vendor/NAME, then
# `scripts/vendor-sdk.sh diff`), mend our code where the SDK changed, and run scripts/check.sh.
set -euo pipefail
cd "$(dirname "$0")/.."
root=$PWD

# The SDK's crates that the workspace builds (Cargo.lock), and the one of ruma's.
sdk_crates=(matrix-sdk matrix-sdk-base matrix-sdk-common matrix-sdk-crypto matrix-sdk-indexeddb
    matrix-sdk-sqlite matrix-sdk-store-encryption matrix-sdk-ui)
ruma_crate=ruma-client-api

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

# Prints the lines of crates.io's index for crate $1: one JSON object per published version.
index() {
    local name=$1 prefix
    case ${#name} in
        1) prefix=1 ;;
        2) prefix=2 ;;
        3) prefix=3/${name:0:1} ;;
        *) prefix=${name:0:2}/${name:2:2} ;;
    esac
    curl -fsS "https://index.crates.io/$prefix/$name"
}

# Unpacks the published crate $1 at version $2 into $work/published/$1-$2, from cargo's
# download cache if it has the file, else from crates.io, and checks it against the index.
fetch() {
    local name=$1 version=$2 file want have
    file=$(find ~/.cargo/registry/cache -name "$name-$version.crate" -print -quit 2> /dev/null || true)
    if [ -z "$file" ]; then
        file=$work/$name-$version.crate
        curl -fsSL -o "$file" "https://static.crates.io/crates/$name/$name-$version.crate"
    fi
    want=$(index "$name" | python3 -Ic 'import json, sys
for line in sys.stdin:
    entry = json.loads(line)
    if entry["vers"] == sys.argv[1]:
        print(entry["cksum"])' "$version")
    have=$(sha256sum "$file" | cut -d' ' -f1)
    if [ -z "$want" ] || [ "$want" != "$have" ]; then
        echo "$name $version: the checksum is $have, crates.io's index says '${want}'" >&2
        exit 1
    fi
    mkdir -p "$work/published"
    tar -xzf "$file" -C "$work/published"
}

# Copies the published crate $1 at version $2 to the folder $3, as a copy in vendor/ is made.
copy() {
    local name=$1 version=$2 dest=$3 leftover
    [ -d "$work/published/$name-$version" ] || fetch "$name" "$version"
    rm -rf "${dest:?}"
    mkdir -p "$dest"
    cp -a "$work/published/$name-$version/." "$dest/"
    for leftover in .cargo-ok .cargo_vcs_info.json Cargo.lock Cargo.toml.orig tests benches \
        examples changelog.d proptest-regressions; do
        rm -rf "${dest:?}/$leftover"
    done
    python3 -I - "$dest/Cargo.toml" << 'EOF'
import re, sys
path = sys.argv[1]
kept, skipping = [], False
for line in open(path).read().split("\n"):
    if re.match(r"^\[", line):
        skipping = line.strip() in ("[[test]]", "[[bench]]", "[[example]]")
    if not skipping:
        kept.append(line)
open(path, "w").write("\n".join(kept))
EOF
}

# The version a manifest gives its package.
version_of() {
    python3 -Ic 'import sys, tomllib; print(tomllib.load(open(sys.argv[1], "rb"))["package"]["version"])' "$1"
}

# The newest published version of crate $1 that the requirement $2 accepts, as cargo would
# pick it (a plain or ^ requirement, or an = one).
newest() {
    index "$1" | python3 -Ic 'import json, sys
req = sys.argv[1].replace(" ", "")
exact = req.startswith("=")
low = tuple(int(n) for n in req.lstrip("^=").split("."))
low += (0,) * (3 - len(low))
def accepted(v):
    if exact:
        return v == low
    if low[0] > 0:
        return low <= v < (low[0] + 1, 0, 0)
    if low[1] > 0:
        return low <= v < (0, low[1] + 1, 0)
    return v == low
best = None
for line in sys.stdin:
    entry = json.loads(line)
    if entry["yanked"] or "-" in entry["vers"] or "+" in entry["vers"]:
        continue
    v = tuple(int(n) for n in entry["vers"].split("."))
    if accepted(v) and (best is None or v > best[0]):
        best = (v, entry)
if best is None:
    sys.exit("no published version of this crate is accepted by " + sys.argv[1])
print(best[1]["vers"])
for dep in best[1]["deps"]:
    if dep["name"] == "ruma-client-api":
        print(dep["req"])' "$2"
}

# What vendor/$1 has that the published crate of the same version has not, as a diff to
# apply with `patch -p1` in vendor/$1, written to vendor/$1.patch (and none if nothing).
make_diff() {
    local name=$1 version status=0
    version=$(version_of "vendor/$name/Cargo.toml")
    rm -rf "$work/a" "$work/b"
    copy "$name" "$version" "$work/a"
    cp -a "vendor/$name" "$work/b"
    (cd "$work" && diff -ruN a b) > "$work/$name.patch" || status=$?
    case $status in
        0)
            rm -f "vendor/$name.patch"
            echo "$name $version: as published"
            ;;
        1)
            # (Without the times of the files, which say nothing.)
            sed -E 's/^(---|\+\+\+) ([^\t]*)\t.*/\1 \2/' "$work/$name.patch" > "vendor/$name.patch"
            echo "$name $version: vendor/$name.patch, $(grep -c '^diff ' "vendor/$name.patch") files"
            ;;
        *) echo "$name: diff failed" >&2; exit 1 ;;
    esac
}

if [ "${1:-}" = diff ]; then
    for dir in vendor/*/; do
        make_diff "$(basename "$dir")"
    done
    exit 0
fi

new=${1:-}
[[ "$new" =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]] || { sed -n '2,20p' "$0" | sed 's/^# \{0,1\}//' >&2; exit 2; }
if [ -n "$(git status --porcelain -- vendor Cargo.toml Cargo.lock crates/*/Cargo.toml)" ]; then
    echo "vendor/ or a manifest has changes that are not committed; commit them first" >&2
    exit 1
fi
old=$(version_of vendor/matrix-sdk/Cargo.toml)

for name in "${sdk_crates[@]}"; do
    copy "$name" "$new" "vendor/$name"
done
# The ruma-client-api of the newest ruma that the new matrix-sdk-base accepts.
ruma_req=$(python3 -Ic 'import sys, tomllib
print(tomllib.load(open(sys.argv[1], "rb"))["dependencies"]["ruma"]["version"])' vendor/matrix-sdk-base/Cargo.toml)
api_req=$(newest ruma "$ruma_req" | sed -n 2p)
api=$(newest "$ruma_crate" "$api_req" | sed -n 1p)
copy "$ruma_crate" "$api" "vendor/$ruma_crate"
echo "Copied: the SDK's crates at $new (they were at $old), $ruma_crate $api."

# Our changes, each where it belongs.
applied=() failed=()
for diff in vendor/*.patch; do
    name=$(basename "$diff" .patch)
    if out=$(patch -p1 --forward --batch --no-backup-if-mismatch -d "vendor/$name" -i "$root/$diff" 2>&1); then
        applied+=("$name")
    else
        if grep -q 'previously applied' <<< "$out"; then
            failed+=("$name (it looks applied already: is the change in this release? Then it can go)")
        else
            failed+=("$name: $(cd vendor && find "$name" -name '*.rej' | tr '\n' ' ')")
        fi
    fi
done

# What our manifests ask for of the SDK.
for manifest in Cargo.toml crates/*/Cargo.toml; do
    sed -i -E "/^matrix-sdk[-a-z]* *=/ s/version = \"$old\"/version = \"$new\"/" "$manifest"
done
resolved=0
cargo metadata --format-version 1 2> "$work/metadata.log" > /dev/null || resolved=$?
cat "$work/metadata.log" >&2
[ "$resolved" -eq 0 ] || echo "cargo could not resolve the new versions: see above" >&2
# A copy that something else's requirement does not accept is left aside by cargo, which
# then takes the published crate as well: the build would not have our changes.
unused=$(sed -n 's/^warning: patch `\([^ ]*\) v.*` was not used in the crate graph$/\1/p' "$work/metadata.log")
if [ -n "$unused" ]; then
    echo "Not used, because something asks for another version (cargo tree -i NAME@$old says what):" >&2
    printf '  %s\n' $unused >&2
fi

echo "Applied: ${applied[*]:-none}"
if [ "${#failed[@]}" -gt 0 ]; then
    echo "Did not apply:"
    printf '  %s\n' "${failed[@]}"
    echo "Mend each in vendor/NAME (the hunks that failed are in the .rej files; delete those),"
    echo "then run scripts/vendor-sdk.sh diff, and the entries in vendor/README.md."
    exit 1
fi
[ "$resolved" -eq 0 ] && [ -z "$unused" ]
