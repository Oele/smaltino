# shellcheck shell=bash
# The guard that keeps a lab asaroton's connections on this machine (scripts/lab-noegress.c
# says why it is this and not asaroton's configuration or systemd's IPAddressDeny=), for the
# scripts that start one (scripts/lab.sh, scripts/lab-oauth.sh), which source this from the
# repository's root: built into .lab/ where it is not there or its source is newer, and
# loaded into the server with LD_PRELOAD. (Built aside and moved into place: a server that has
# it loaded keeps the one it has, and two starts at once do not build into the same file.)
NOEGRESS=.lab/lab-noegress.so
noegress_build() {
    [ ! -f "$NOEGRESS" ] || [ scripts/lab-noegress.c -nt "$NOEGRESS" ] || return 0
    cc -shared -fPIC -O2 -Wall -o "$NOEGRESS.$$" scripts/lab-noegress.c -ldl
    mv -f "$NOEGRESS.$$" "$NOEGRESS"
}
# Whether the server with that pid has the guard loaded (also one built anew since, which
# the process still has as "(deleted)").
noegress_loaded() { grep -Eq '/lab-noegress\.so( \(deleted\))?$' "/proc/$1/maps" 2>/dev/null; }
