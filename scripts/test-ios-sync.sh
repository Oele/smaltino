#!/usr/bin/env bash
# Run the real sync and rsync locally, with a temporary home for the receiving end.
set -euo pipefail
tmp=$(mktemp -d)
trap 'rm -rf -- "$tmp"' EXIT
trap 'echo "iOS sync fixture failed on line $LINENO" >&2' ERR
to=$tmp/home/src/smaltino
mkdir -p "$tmp"/{bin,from/{scripts,crates,ios}} "$to"/{crates,ios/{build,generated,xcuserdata}}
cp "$(dirname "$0")/ios.sh" "$tmp/from/scripts/"
cd "$tmp/from"
# The sync reads the pinned revision before looking for a local Cargo mirror.
touch Cargo.lock
cat > "$tmp/bin/git" <<'GIT'
#!/bin/sh
[ "$1" = ls-files ] && find scripts crates ios -type f
GIT
cat > "$tmp/bin/ssh" <<'SSH'
#!/bin/sh
set -eu
[ "$1" != -o ] || exit 0  # Destination already created.
[ "$1" = fixture ] && [ "$2" = rsync ] && [ "$3" = --server ] || exit 1
shift
cd "$HOME"
exec "$@"
SSH
chmod +x "$tmp"/bin/*
copy() {
    env -i HOME="$tmp/home" PATH="$tmp/bin:$PATH" SMALTINO_MAC=fixture SMALTINO_IOS_TREE= \
        RSYNC_RSH=ssh scripts/ios.sh sync
}

# Two different sources with the same size. One also has the same timestamp.
for file in crates/older.rs crates/equal.rs ios/App.swift; do
    echo old > "$to/$file"
    echo new > "$file"
done
echo same > crates/same.rs
cp crates/same.rs "$to/crates/"
ln "$to/crates/same.rs" "$tmp/original"
touch -t 202001010000 crates/older.rs ios/App.swift crates/same.rs
touch -t 202101010000 "$to"/crates/* "$to/ios/App.swift" crates/equal.rs "$tmp/unchanged"
touch -t 202201010000 "$tmp/build"
touch scripts/channel.sh "$to/ios/Removed.swift" "$to"/ios/{build,generated,xcuserdata}/keep
copy
for file in crates/older.rs crates/equal.rs ios/App.swift; do
    cmp "$file" "$to/$file"
    [[ "$to/$file" -nt "$tmp/build" ]]
done
[[ "$tmp/original" -ef "$to/crates/same.rs" ]]
[[ ! "$tmp/original" -nt "$tmp/unchanged" && ! "$tmp/original" -ot "$tmp/unchanged" ]]
[[ -x "$to/scripts/ios.sh" && ! -e "$to/scripts/channel.sh" && ! -e "$to/ios/Removed.swift" ]]
for dir in build generated xcuserdata; do
    [[ -e "$to/ios/$dir/keep" ]]
done
# A repeat must leave the newly installed source alone too.
ln "$to/crates/older.rs" "$tmp/installed"
copy
[[ "$tmp/installed" -ef "$to/crates/older.rs" && "$tmp/installed" -nt "$tmp/build" ]]
