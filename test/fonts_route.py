"""Serve the page's web fonts from local stand-ins so the headless tests run offline.

The test browser can't reach fonts.googleapis.com, and a failed stylesheet or font request shows
up as a console error, which the tests treat as a failure. setup(context) answers those requests
locally: the stylesheet maps each family the page asks for to an installed font (via fontconfig),
and the font files are served from disk under fonts.gstatic.com/local/.
"""
import pathlib
import subprocess
import urllib.parse

# Family the page asks for -> fontconfig pattern for a local stand-in with similar metrics.
STAND_INS = {"Archivo": "Fira Sans", "Share Tech Mono": "DejaVu Sans Mono"}


def _font_file(pattern):
    try:
        out = subprocess.run(["fc-match", "-f", "%{file}", pattern], capture_output=True, text=True, timeout=10).stdout.strip()
    except (OSError, subprocess.SubprocessError):
        return None
    return out if out and pathlib.Path(out).is_file() else None


def setup(context):
    files = {}

    def css(route):
        query = urllib.parse.parse_qs(urllib.parse.urlparse(route.request.url).query)
        rules = []
        for fam in query.get("family", []):
            name = fam.split(":")[0]
            path = _font_file(STAND_INS.get(name, name))
            if not path:
                continue
            key = f"{len(files)}{pathlib.Path(path).suffix}"
            files[key] = path
            rules.append(
                f"@font-face {{ font-family: '{name}'; src: url(https://fonts.gstatic.com/local/{key}); "
                "font-weight: 100 900; font-stretch: 50% 200%; font-display: block; }"
            )
        route.fulfill(status=200, content_type="text/css", body="\n".join(rules))

    def font(route):
        path = files.get(route.request.url.rsplit("/", 1)[-1])
        if path:
            route.fulfill(status=200, content_type="font/ttf", body=pathlib.Path(path).read_bytes(),
                          headers={"Access-Control-Allow-Origin": "*"})
        else:
            route.fulfill(status=404, body="")

    context.route("https://fonts.googleapis.com/**", css)
    context.route("https://fonts.gstatic.com/**", font)
