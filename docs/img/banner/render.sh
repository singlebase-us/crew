#!/usr/bin/env bash
# Renders banner.html (light theme) to docs/img/banner.jpg and profile.html to docs/img/profile.jpg,
# both 2560 x 1280 (1280 x 640 at 2x).
# Needs Chrome (CHROME=..., default google-chrome), Python 3 with Pillow, and the JetBrains Mono and
# Noto Sans CJK SC fonts. JPEG quality 88 with 4:4:4 chroma keeps the screenshot's small text clean.
# banner.html renders dark by default and light with #light; only the light one is published.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
chrome=${CHROME:-google-chrome}
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
shoot() { # <page and fragment> <output jpg>
  "$chrome" --headless=new --disable-gpu --hide-scrollbars --force-device-scale-factor=2 \
    --window-size=1280,640 --allow-file-access-from-files --screenshot="$tmp/shot.png" \
    "file://$here/$1" 2>/dev/null
  python3 - "$tmp/shot.png" "$2" <<'PY'
import sys
from PIL import Image
Image.open(sys.argv[1]).convert("RGB").save(sys.argv[2], quality=88, subsampling=0, optimize=True, progressive=True)
PY
}
shoot "banner.html#light" "$here/../banner.jpg"
shoot "profile.html" "$here/../profile.jpg"
ls -l "$here/../banner.jpg" "$here/../profile.jpg"
