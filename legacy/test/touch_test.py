"""Multi-finger input when the browser reports only some fingers as moved.

Some browsers, when touch events back up, keep delivering moves for one finger and starve the
others. The page must still update every finger, because each touch event lists every finger's
current position. These checks send touch events whose changedTouches name only one finger while
all of them have moved.
"""
import importlib.util
import json
import pathlib
import subprocess
import sys
import time

from playwright.sync_api import sync_playwright

ROOT = pathlib.Path(__file__).resolve().parent.parent
PORT = 8780
server = subprocess.Popen([sys.executable, "-m", "http.server", str(PORT), "--bind", "127.0.0.1"],
                          cwd=ROOT / "dist", stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
time.sleep(0.8)
spec = importlib.util.spec_from_file_location("fonts", ROOT / "test" / "fonts_route.py")
fonts = importlib.util.module_from_spec(spec)
spec.loader.exec_module(fonts)
results = []


def check(name, ok, detail=""):
    results.append((name, bool(ok), detail))
    print(("PASS " if ok else "FAIL ") + name + (f"  [{detail}]" if detail else ""), flush=True)


SPY_JS = """() => { const a = window.__twoop.audio; if (!a.__s) { a.__s = a.send; a.send = (m) => { window.__msgs.push(JSON.parse(JSON.stringify(m))); a.__s(m); }; } window.__msgs = []; }"""
# Dispatch a touchmove on `sel` where every finger in `pts` (identifier -> [clientX, clientY]) has
# moved but changedTouches lists only the first one.
STARVED_MOVE_JS = """([sel, pts]) => {
  const el = document.querySelector(sel);
  const touches = Object.entries(pts).map(([id, [x, y]]) => new Touch({ identifier: +id, target: el, clientX: x, clientY: y, radiusX: 4, radiusY: 4, force: 1 }));
  el.dispatchEvent(new TouchEvent('touchmove', { touches, targetTouches: touches, changedTouches: [touches[0]], bubbles: true, cancelable: true }));
}"""


def run(p):
    browser = p.chromium.launch(args=["--autoplay-policy=no-user-gesture-required"])
    ctx = browser.new_context(viewport={"width": 390, "height": 844}, device_scale_factor=2, is_mobile=True, has_touch=True)
    fonts.setup(ctx)
    page = ctx.new_page()
    errors = []
    page.on("pageerror", lambda e: errors.append(str(e)))
    page.on("console", lambda m: errors.append(m.text) if m.type == "error" else None)
    page.goto(f"http://127.0.0.1:{PORT}/preview.html#debug")
    page.wait_for_timeout(400)
    page.click("#startBtn")
    page.wait_for_function("() => window.__twoop && window.__twoop.audio.send", timeout=8000)
    page.wait_for_timeout(400)
    cdp = ctx.new_cdp_session(page)
    box = page.locator("#kb").bounding_box()

    def touch(kind, pts):
        cdp.send("Input.dispatchTouchEvent", {"type": kind, "touchPoints": [
            {"x": x, "y": y, "id": i, "radiusX": 4, "radiusY": 4, "force": 1} for (x, y, i) in pts]})

    for mode in ("cont", "round"):
        page.evaluate("(m) => Object.assign(window.__twoop.kb, { xPitch: m, xRetrig: false, yRetrig: false })", mode)
        rows = page.evaluate("() => window.__twoop.layout.rows.slice(0, 3).map(r => r.keysTop + r.keysH * 0.85)")
        x0 = box["x"] + 30
        touch("touchStart", [(x0, box["y"] + y, i + 1) for i, y in enumerate(rows)])
        page.wait_for_timeout(100)
        ids = page.evaluate("() => [...window.__twoop.ptrs.keys()]")
        vids = page.evaluate("() => [...window.__twoop.ptrs.values()].map(s => s.vid)")
        page.evaluate(SPY_JS)
        steps = 24
        for k in range(1, steps + 1):
            x = x0 + (box["width"] - 60) * k / steps
            pts = {i[1:]: [x + 5 * j, box["y"] + rows[j]] for j, i in enumerate(ids)}
            page.evaluate(STARVED_MOVE_JS, ["#kb", pts])
            page.wait_for_timeout(16)
        msgs = page.evaluate("() => window.__msgs")
        per = {v: [m["b"] for m in msgs if m["t"] == "b" and m["id"] == v] for v in vids}
        counts = [len(per[v]) for v in vids]
        finals = [round(per[v][-1], 2) if per[v] else None for v in vids]
        want = 4 if mode == "cont" else 3
        check(f"{mode}: all three fingers keep bending when only one is reported as moving",
              all(ids) and len(ids) == 3 and all(c >= want for c in counts) and all(f is not None and f > 5 for f in finals),
              f"bend messages per finger {counts}, final bends {finals}")
        touch("touchEnd", [])
        page.wait_for_timeout(400)

    # Vertical slide (mod) on two fingers, only one reported.
    page.evaluate("() => Object.assign(window.__twoop.kb, { xPitch: 'step', xRetrig: true, yRetrig: false, yFrom: 'touch' })")
    rows = page.evaluate("() => window.__twoop.layout.rows.slice(0, 2).map(r => r.keysTop + r.keysH * 0.6)")
    xs = [box["x"] + 60, box["x"] + 200]
    touch("touchStart", [(xs[j], box["y"] + rows[j], j + 1) for j in range(2)])
    page.wait_for_timeout(100)
    ids = page.evaluate("() => [...window.__twoop.ptrs.keys()]")
    vids = page.evaluate("() => [...window.__twoop.ptrs.values()].map(s => s.vid)")
    page.evaluate(SPY_JS)
    for k in range(1, 13):
        pts = {i[1:]: [xs[j], box["y"] + rows[j] - 6 * k] for j, i in enumerate(ids)}
        page.evaluate(STARVED_MOVE_JS, ["#kb", pts])
        page.wait_for_timeout(16)
    msgs = page.evaluate("() => window.__msgs")
    ex = {v: [m["e"] for m in msgs if m["t"] == "x" and m["id"] == v] for v in vids}
    check("slide: both fingers' up/down slides update when only one is reported", all(len(ex[v]) >= 6 and ex[v][-1] > 0.1 for v in vids),
          json.dumps({str(v): [len(ex[v]), round(ex[v][-1], 2) if ex[v] else None] for v in vids}))
    touch("touchEnd", [])
    page.wait_for_timeout(300)

    # Piano roll: a pinch where only one finger is reported still zooms by both fingers' spread.
    page.click("#fabRoll")
    page.wait_for_timeout(500)
    rb = page.locator("#rollCv").bounding_box()
    g = page.evaluate("() => { const r = window.__twoop.roll; return { ppb: r.ppb, gridT: r.gridT, gridB: r.gridB, keysW: r.keysW, W: r.W }; }")
    cy = rb["y"] + (g["gridT"] + g["gridB"]) / 2
    cx = rb["x"] + (g["keysW"] + g["W"]) / 2
    touch("touchStart", [(cx - 40, cy, 1)])
    page.wait_for_timeout(30)
    touch("touchStart", [(cx - 40, cy, 1), (cx + 40, cy, 2)])
    page.wait_for_timeout(50)
    ids = page.evaluate("() => [...window.__twoop.rptr.keys()]")
    for k in range(1, 11):
        pts = {ids[0][1:]: [cx - 40 - 4 * k, cy], ids[1][1:]: [cx + 40 + 4 * k, cy]}
        page.evaluate(STARVED_MOVE_JS, ["#rollCv", pts])
        page.wait_for_timeout(16)
    ppb = page.evaluate("() => window.__twoop.roll.ppb")
    want = g["ppb"] * (160 / 80)
    check("roll pinch: zoom follows both fingers when only one is reported", abs(ppb - want) / want < 0.05, f"ppb {g['ppb']:.1f} -> {ppb:.1f}, want {want:.1f}")
    touch("touchEnd", [])
    page.wait_for_timeout(200)
    check("no console errors", not errors, "; ".join(errors[:3]))
    browser.close()


try:
    with sync_playwright() as p:
        run(p)
finally:
    server.terminate()
bad = [r for r in results if not r[1]]
print(f"\n{len(results) - len(bad)}/{len(results)} checks passed")
sys.exit(1 if bad else 0)
