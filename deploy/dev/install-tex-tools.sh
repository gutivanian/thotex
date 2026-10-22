#!/usr/bin/env bash
# TeX Live packages behind ThoTeX's TeX tools (run once on the dev VM, as the
# owner of the TeX Live tree). They live in /home/hatch/texlive, so they
# survive a VM reboot, unlike apt packages.
#
#   code check ........ chktex
#   compare versions .. latexdiff (+ ulem for its markup)
#   arXiv package ..... latexpand
#   HTML / ODT ........ make4ht tex4ht luaxml
#   SVG figures ....... dvisvgm
#   snippet preview ... preview
#   Arabic test font .. amiri
#
# ODT export also needs the `zip` program (apt: zip). The API reports what is
# available at GET /api/v1/tex/tools; missing tools disable their menu items.
set -euo pipefail
TLMGR="${TLMGR:-/home/hatch/texlive/2026/bin/x86_64-linux/tlmgr}"
"$TLMGR" install chktex latexdiff ulem latexpand make4ht tex4ht luaxml dvisvgm preview amiri
command -v zip >/dev/null || echo "note: 'zip' is missing; ODT export needs it (apt-get install -y zip)"
echo "done; restart thotex-api so it re-reads the package list (or wait an hour)"
