#!/usr/bin/env bash
# Builds the design kit: the web app's own list components (web/design-kit/kit.tsx, which
# takes them from web/src unchanged) as what the design system serves as its components, so
# that a mock-up on the design canvas is made of the real thing.
#
#   web/design-kit/dist/bundle.js   one classic script that sets window.Smaltino, on the
#                                   React 18 of the page it is loaded in
#   web/design-kit/dist/bundle.css  the app's own styles for them (theme.css, tokens.css,
#                                   styles.css), held inside Smaltino.SmaltinoRoot
#
# In the design system, bundle.js is components/bundle.js as it is; bundle.css is the part of
# components/bundle.css under its line "The web app's own styles" (the part above it draws the
# components that are not in the kit yet). See web/design-kit/build.mjs for how.
set -euo pipefail
cd "$(dirname "$0")/../web"
[ -d node_modules ] || pnpm install --frozen-lockfile --offline
node design-kit/build.mjs
ls -l design-kit/dist/bundle.js design-kit/dist/bundle.css | awk '{printf "%s: %.1f KB\n", $NF, $5/1024}'
