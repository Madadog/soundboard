#!/usr/bin/env python3
"""Assemble the publishable page, the sibling worklet file and a local preview."""
import json
import pathlib

root = pathlib.Path(__file__).parent
src = root / "src"
dist = root / "dist"
dist.mkdir(exist_ok=True)

engine = (src / "engine.js").read_text()
processor = (src / "processor.js").read_text()
presets = (src / "presets.js").read_text()
roll = (src / "roll.js").read_text()
page = (src / "app.html").read_text()

for marker in ("/*@@ENGINE@@*/", "/*@@PROCESSOR@@*/", "/*@@PRESETS@@*/", "/*@@ROLL@@*/"):
    assert page.count(marker) == 1, marker

page = (
    page.replace("/*@@ENGINE@@*/", engine.strip())
    .replace("/*@@PROCESSOR@@*/", json.dumps(processor))
    .replace("/*@@PRESETS@@*/", presets.strip())
    .replace("/*@@ROLL@@*/", roll.strip())
)
(dist / "index.html").write_text(page)
(dist / "fm2op-worklet.js").write_text(engine.strip() + "\n\n" + processor)

# Local stand-in for the artifact skeleton (charset, viewport, small reset).
skeleton = (
    '<!doctype html><html><head><meta charset="utf-8">'
    '<meta name="viewport" content="width=device-width, initial-scale=1, viewport-fit=cover">'
    "<style>:root{color-scheme:light;padding-top:env(safe-area-inset-top,0px);"
    "padding-bottom:env(safe-area-inset-bottom,0px)}body{margin:0;font:14px system-ui,sans-serif}"
    "img{max-width:100%}[hidden]{display:none!important}</style></head><body>\n"
)
(dist / "preview.html").write_text(skeleton + page + "\n</body></html>\n")
print("index.html", len(page), "bytes;", "worklet", len(engine) + len(processor), "bytes")
