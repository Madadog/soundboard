"""Headless checks of the piano roll: touch editing, navigation, per-note bends and slides, recording."""
import importlib.util
import json
import pathlib
import subprocess
import sys
import time

from playwright.sync_api import sync_playwright

ROOT = pathlib.Path(__file__).resolve().parent.parent
SHOTS = ROOT / "test" / "shots"
SHOTS.mkdir(exist_ok=True)
PORT = 8767
server = subprocess.Popen([sys.executable, "-m", "http.server", str(PORT), "--bind", "127.0.0.1"],
                          cwd=ROOT / "dist", stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
time.sleep(0.8)
URL = f"http://127.0.0.1:{PORT}/preview.html#debug"
spec = importlib.util.spec_from_file_location("fonts", ROOT / "test" / "fonts_route.py")
fonts = importlib.util.module_from_spec(spec)
spec.loader.exec_module(fonts)
results = []


def check(name, ok, detail=""):
    results.append((name, bool(ok), detail))
    print(("PASS " if ok else "FAIL ") + name + (f"  [{detail}]" if detail else ""), flush=True)


def curve(pts, t):
    if not pts:
        return 0
    if t <= pts[0][0]:
        return pts[0][1]
    if t >= pts[-1][0]:
        return pts[-1][1]
    for a, b in zip(pts, pts[1:]):
        if a[0] <= t <= b[0]:
            return a[1] + (b[1] - a[1]) * (t - a[0]) / max(1e-9, b[0] - a[0])
    return pts[-1][1]


RMS_JS = """() => { const a = window.__twoop.audio.an; const b = new Float32Array(2048);
  a.getFloatTimeDomainData(b); let s = 0; for (const x of b) s += x * x; return Math.sqrt(s / b.length); }"""
SPY_JS = """() => { const a = window.__twoop.audio; if (!a.__s) { a.__s = a.send; a.send = (m) => { window.__msgs.push(JSON.parse(JSON.stringify(m))); a.__s(m); }; } window.__msgs = []; }"""
GEOM_JS = """() => { const r = window.__twoop.roll; return { keysW: r.keysW, x0: r.x0, ppb: r.ppb, top: r.top, rowH: r.rowH,
  gridT: r.gridT, gridB: r.gridB, laneT: r.laneT, laneB: r.laneB, W: r.W, H: r.H, view: r.view, from: r.from }; }"""
NOTES_JS = "() => JSON.parse(window.__twoop.notesJson())"
SEL_JS = "() => [...window.__twoop.roll.sel]"


def launch(p, w, h, mobile, scheme):
    browser = p.chromium.launch(args=["--autoplay-policy=no-user-gesture-required"])
    ctx = browser.new_context(viewport={"width": w, "height": h}, device_scale_factor=2,
                              is_mobile=mobile, has_touch=mobile, color_scheme=scheme)
    fonts.setup(ctx)
    page = ctx.new_page()
    errors = []
    page.on("console", lambda m: errors.append(m.text) if m.type == "error" else None)
    page.on("pageerror", lambda e: errors.append(str(e)))
    page.goto(URL)
    page.wait_for_timeout(500)
    page.click("#startBtn")
    page.wait_for_function("() => window.__twoop && window.__twoop.audio.send", timeout=8000)
    page.wait_for_timeout(200)
    return browser, ctx, page, errors


class Roll:
    """Touch helpers in roll coordinates (beats, MIDI pitch)."""

    def __init__(self, page, ctx):
        self.page = page
        self.cdp = ctx.new_cdp_session(page)

    def geom(self):
        return self.page.evaluate(GEOM_JS)

    def box(self):
        return self.page.locator("#rollCv").bounding_box()

    def view(self, **kw):
        self.page.evaluate("(kw) => Object.assign(window.__twoop.roll, kw)", kw)

    def xy(self, b, p):
        g = self.geom()
        return g["keysW"] + (b - g["x0"]) * g["ppb"], g["gridT"] + (g["top"] - p) * g["rowH"] + g["rowH"] / 2

    def lane_y(self, v, lane):
        g = self.geom()
        top, bot = g["laneT"] + 8, g["laneB"] - 8
        if lane == "vel":
            return bot - v * (bot - top)
        rng = self.page.evaluate("() => window.__twoop.rollUi.range") if lane == "bend" else 1
        return (top + bot) / 2 - (v / rng) * ((bot - top) / 2)

    def touch(self, kind, pts, box=None):
        bx = box or self.box()
        self.cdp.send("Input.dispatchTouchEvent", {"type": kind, "touchPoints": [
            {"x": bx["x"] + x, "y": bx["y"] + y, "id": i, "radiusX": 4, "radiusY": 4, "force": 1} for (x, y, i) in pts]})

    def tap(self, x, y, hold=40):
        self.touch("touchStart", [(x, y, 1)])
        self.page.wait_for_timeout(hold)
        self.touch("touchEnd", [])
        self.page.wait_for_timeout(60)

    def drag(self, x0, y0, x1, y1, steps=16, pause=150, tid=1):
        self.touch("touchStart", [(x0, y0, tid)])
        if pause:
            self.page.wait_for_timeout(pause)
        for i in range(1, steps + 1):
            self.touch("touchMove", [(x0 + (x1 - x0) * i / steps, y0 + (y1 - y0) * i / steps, tid)])
            self.page.wait_for_timeout(8)
        self.touch("touchEnd", [])
        self.page.wait_for_timeout(80)

    def two(self, a0, b0, a1, b1, steps=12):
        """Two fingers from a0/b0 to a1/b1 (canvas coordinates)."""
        self.touch("touchStart", [(a0[0], a0[1], 1)])
        self.page.wait_for_timeout(30)
        self.touch("touchStart", [(a0[0], a0[1], 1), (b0[0], b0[1], 2)])
        for i in range(1, steps + 1):
            f = i / steps
            a = (a0[0] + (a1[0] - a0[0]) * f, a0[1] + (a1[1] - a0[1]) * f)
            b = (b0[0] + (b1[0] - b0[0]) * f, b0[1] + (b1[1] - b0[1]) * f)
            self.touch("touchMove", [(a[0], a[1], 1), (b[0], b[1], 2)])
            self.page.wait_for_timeout(10)
        self.touch("touchEnd", [(b1[0], b1[1], 2)])
        self.page.wait_for_timeout(20)
        self.touch("touchEnd", [])
        self.page.wait_for_timeout(80)


def find(notes, **kw):
    out = []
    for n in notes:
        if all(abs(n[k] - v) < 1e-6 for k, v in kw.items()):
            out.append(n)
    return out


def undo_all(page):
    for _ in range(200):
        if page.evaluate("() => document.getElementById('rUndo').disabled"):
            break
        page.click("#rUndo")


def phone(p):
    browser, ctx, page, errors = launch(p, 390, 844, True, "light")
    r = Roll(page, ctx)
    page.click("#fabRoll")
    page.wait_for_timeout(500)
    g = r.geom()
    bed = page.evaluate("() => getComputedStyle(document.querySelector('.bed')).display")
    check("phone: roll opens full screen", g["view"] == "roll" and bed == "none" and g["W"] > 300 and g["H"] > 500, f"{g['view']} bed={bed} {g['W']}x{g['H']}")
    tb = page.evaluate("""() => { const b = [...document.querySelectorAll('.rtools button')].map(e => e.getBoundingClientRect());
        const rows = new Set(b.map(r => Math.round(r.top))); const t = document.querySelector('.rtools').getBoundingClientRect();
        return { rows: rows.size, h: Math.round(t.height), right: Math.max(...b.map(r => r.right)), tr: t.right }; }""")
    check("phone: toolbar fits in two rows", tb["rows"] == 2 and tb["right"] <= tb["tr"] + 0.5, json.dumps(tb))
    notes = page.evaluate(NOTES_JS)
    hint = page.evaluate("() => !document.getElementById('rHint').hidden")
    check("phone: example pattern loaded with hint", len(notes) == 27 and hint, f"{len(notes)} notes, hint={hint}")
    # everything in the example is in view after fitting
    lo, hi = min(n["p"] for n in notes), max(n["p"] for n in notes)
    y_hi, y_lo = r.xy(0, hi)[1], r.xy(0, lo)[1]
    check("phone: fitted view shows the whole pattern", g["gridT"] <= y_hi - g["rowH"] / 2 + 0.5 and y_lo + g["rowH"] / 2 <= g["gridB"] + 0.5,
          f"rows {y_hi:.0f}..{y_lo:.0f} within {g['gridT']}..{g['gridB']}, rowH {g['rowH']:.1f}")
    page.screenshot(path=str(SHOTS / "roll_phone_1_example.png"))

    # Transport
    page.evaluate(SPY_JS)
    page.click("#rPlay")
    page.wait_for_timeout(1300)
    st = page.evaluate("() => ({ posB: window.__twoop.roll.posB, playing: window.__twoop.roll.playing, ids: window.__twoop.roll.playingIds.size })")
    rms = page.evaluate(RMS_JS)
    msgs = page.evaluate("() => window.__msgs")
    seq = [m for m in msgs if m["t"] == "seq"]
    check("play: engine gets the pattern and starts", seq and len(seq[-1]["notes"]) == 27 and any(m["t"] == "play" for m in msgs), f"{len(seq)} seq msgs")
    check("play: playhead advances and notes sound", st["playing"] and 1.5 < st["posB"] < 3.5 and st["ids"] >= 3 and rms > 0.01,
          f"posB={st['posB']:.2f} sounding={st['ids']} rms={rms:.3f}")
    page.screenshot(path=str(SHOTS / "roll_phone_2_playing.png"))
    page.click("#rPlay")
    page.wait_for_timeout(700)
    st = page.evaluate("() => ({ playing: window.__twoop.roll.playing, ids: window.__twoop.roll.playingIds.size, v: window.__twoop.audio.count() })")
    check("stop: transport stops and voices release", not st["playing"] and st["ids"] == 0, json.dumps(st))

    # New / undo / redo
    page.click("#rNew")
    n0 = len(page.evaluate(NOTES_JS))
    page.click("#rUndo")
    n1 = len(page.evaluate(NOTES_JS))
    page.click("#rRedo")
    n2 = len(page.evaluate(NOTES_JS))
    check("new pattern, undo brings it back, redo clears again", (n0, n1, n2) == (0, 27, 0), str((n0, n1, n2)))
    check("hint is gone once the pattern is edited", page.evaluate("() => document.getElementById('rHint').hidden"))

    # Draw tool on an empty pattern
    r.view(x0=0, ppb=40, top=72, rowH=16)
    x, y = r.xy(1.1, 60)
    r.tap(x, y)
    notes = page.evaluate(NOTES_JS)
    check("draw: tap adds a note on the grid", len(notes) == 1 and find(notes, s=1, p=60, d=0.5), json.dumps(notes))
    check("draw: drawing leaves the selection alone", page.evaluate(SEL_JS) == [])
    x, y = r.xy(2.1, 64)
    x1, _ = r.xy(3.4, 64)
    r.drag(x, y, x1, y, pause=150)
    notes = page.evaluate(NOTES_JS)
    check("draw: drag on empty space sets the length", find(notes, s=2, p=64, d=1.5), json.dumps(notes))
    x, y = r.xy(0.05, 67)
    x1, _ = r.xy(1.0, 67)
    r.drag(x, y, x1, y, pause=0)
    notes = page.evaluate(NOTES_JS)
    check("draw: a quick drag starts where the finger landed", find(notes, s=0, p=67), json.dumps([n for n in notes if n["p"] == 67]))
    x, y = r.xy(1.2, 60)
    x1, y1 = r.xy(1.7, 62)
    r.drag(x, y, x1, y1, pause=150)
    notes = page.evaluate(NOTES_JS)
    check("draw: dragging a note moves it in time and pitch", find(notes, s=1.5, p=62, d=0.5) and not find(notes, p=60), json.dumps(notes))
    x, y = r.xy(3.4, 64)
    x1, _ = r.xy(4.4, 64)
    r.drag(x, y, x1, y, pause=150)
    notes = page.evaluate(NOTES_JS)
    check("draw: dragging a note's end stretches it", find(notes, s=2, p=64, d=2.5), json.dumps([n for n in notes if n["p"] == 64]))
    x, y = r.xy(0.3, 67)
    r.tap(x, y)
    notes = page.evaluate(NOTES_JS)
    check("draw: tapping a note removes it", len(notes) == 2 and not find(notes, p=67), json.dumps(notes))
    page.click("#rUndo")
    a = len(page.evaluate(NOTES_JS))
    page.click("#rRedo")
    b = len(page.evaluate(NOTES_JS))
    check("undo/redo step through single edits", (a, b) == (3, 2), str((a, b)))

    # Navigation: pinch and pan with two fingers, one-finger scroll on the ruler and keys
    before = len(page.evaluate(NOTES_JS))
    r.view(x0=0, ppb=40, top=72, rowH=16)
    g = r.geom()
    cx, cy = (g["keysW"] + g["W"]) / 2, (g["gridT"] + g["gridB"]) / 2
    beat_c = g["x0"] + (cx - g["keysW"]) / g["ppb"]
    r.two((cx - 50, cy), (cx + 50, cy), (cx - 100, cy), (cx + 100, cy))
    g2 = r.geom()
    beat_c2 = g2["x0"] + (cx - g2["keysW"]) / g2["ppb"]
    check("pinch: spreading sideways zooms time around the fingers",
          abs(g2["ppb"] / g["ppb"] - 2) < 0.08 and abs(g2["rowH"] - g["rowH"]) < 0.01 and abs(beat_c2 - beat_c) < 0.1,
          f"ppb {g['ppb']:.1f}->{g2['ppb']:.1f}, rowH {g2['rowH']:.1f}, beat under fingers {beat_c:.2f}->{beat_c2:.2f}")
    r.two((cx, cy - 50), (cx, cy + 50), (cx, cy - 80), (cx, cy + 80))
    g3 = r.geom()
    check("pinch: spreading up and down zooms pitch", abs(g3["rowH"] / g2["rowH"] - 1.6) < 0.08 and abs(g3["ppb"] - g2["ppb"]) < 0.01,
          f"rowH {g2['rowH']:.1f}->{g3['rowH']:.1f}")
    r.two((cx - 40, cy), (cx + 40, cy), (cx - 40 + 60, cy + 30), (cx + 40 + 60, cy + 30))
    g4 = r.geom()
    check("two fingers pan time and pitch together", abs((g3["x0"] - g4["x0"]) * g4["ppb"] - 60) < 3 and abs((g4["top"] - g3["top"]) * g4["rowH"] - 30) < 3,
          f"dx={(g3['x0'] - g4['x0']) * g4['ppb']:.1f}px dy={(g4['top'] - g3['top']) * g4['rowH']:.1f}px")
    check("pinch and pan leave the notes alone", len(page.evaluate(NOTES_JS)) == before)
    r.view(x0=2, ppb=40, top=72, rowH=16)
    g = r.geom()
    r.drag(250, 14, 150, 14, pause=0)
    g2 = r.geom()
    check("ruler: one-finger drag scrolls time", abs((g2["x0"] - g["x0"]) * g["ppb"] - 100) < 3, f"{(g2['x0'] - g['x0']) * g['ppb']:.1f}px")
    xr, _ = r.xy(5.5, 60)
    r.tap(xr, 14)
    check("ruler: tap sets where playback starts", r.geom()["from"] == 5)
    ky = (g["gridT"] + g["gridB"]) / 2
    r.drag(20, ky, 20, ky + 64, pause=0)
    g3 = r.geom()
    check("keys: one-finger drag scrolls pitch", abs((g3["top"] - g2["top"]) * g3["rowH"] - 64) < 3, f"{(g3['top'] - g2['top']) * g3['rowH']:.1f}px")
    r.tap(xr, 14)
    page.wait_for_timeout(60)
    r.tap(xr, 14)
    g4 = r.geom()
    check("ruler: double-tap fits the loop to the screen", abs(g4["ppb"] - (g4["W"] - g4["keysW"] - 8) / 16.4) < 0.5, f"ppb={g4['ppb']:.1f}")

    # Back to the example for bends and lanes
    undo_all(page)
    notes = page.evaluate(NOTES_JS)
    check("undo walks all the way back to the example", len(notes) == 27)

    # Bend tool on a single lead note
    page.click("#tool-bend")
    tip = page.evaluate("() => { const t = document.getElementById('toast'); return t.hidden ? '' : t.textContent; }")
    check("picking a tool explains it once", tip.startswith("Bend:"), tip)
    r.view(x0=6, ppb=80, top=80, rowH=16)
    x, y = r.xy(6.55, 72)
    x1, y1 = r.xy(8.0, 74)
    r.drag(x, y, x1, y1, steps=24, pause=150)
    n = find(page.evaluate(NOTES_JS), s=6.5, p=72)[0]
    b = n["b"] or []
    mono = all(q[1] <= w[1] + 1e-9 for q, w in zip(b, b[1:]))
    check("bend tool: dragging along a note draws its bend, snapping to whole tones",
          b and abs(curve(b, 0) - 0) < 1e-6 and abs(curve(b, 1.5) - 2) < 1e-6 and mono and 0.5 < curve(b, 0.75) < 1.5,
          f"{len(b)} points, start {curve(b, 0):.2f}, mid {curve(b, 0.75):.2f}, end {curve(b, 1.5):.2f}")
    page.evaluate(SPY_JS)
    page.wait_for_timeout(250)
    page.evaluate("() => window.__twoop.sendSeqNow()")
    seq = [m for m in page.evaluate("() => window.__msgs") if m["t"] == "seq"]
    sent = [q for q in seq[-1]["notes"] if q["p"] == 72 and abs(q["s"] - 6.5) < 1e-6] if seq else []
    check("bend tool: the engine receives the note's own curve", sent and sent[0]["b"] == b)

    # Bend one note of a chord: only that note changes
    r.view(x0=3.5, ppb=40, top=70, rowH=14)
    x, y = r.xy(4.3, 64)
    x1, y1 = r.xy(7.8, 63)
    r.drag(x, y, x1, y1, steps=24, pause=150)
    chord = [q for q in page.evaluate(NOTES_JS) if q["s"] == 4 and q["d"] == 4]
    bent = {q["p"]: q["b"] for q in chord}
    check("bend tool: one note of a chord bends on its own", bent.get(64) and abs(curve(bent[64], 3.8) + 1) < 1e-6 and all(bent[k] is None for k in (41, 57, 60)),
          json.dumps({k: (v[-1] if v else None) for k, v in bent.items()}))

    # Select one chord note, then draw its slide in the Mod lane
    page.click("#tool-select")
    r.tap(*r.xy(6, 69))  # an empty tap with Select clears the selection
    x, y = r.xy(5, 60)
    r.tap(x, y)
    sel = page.evaluate(SEL_JS)
    target = find(page.evaluate(NOTES_JS), s=4, p=60)[0]
    check("select: tap picks one note", sel == [target["id"]], f"{sel}")
    page.click("[data-lane=mod]")
    xa, _ = r.xy(4.2, 60)
    xb, _ = r.xy(7.8, 60)
    r.drag(xa, r.lane_y(-0.5, "mod"), xb, r.lane_y(0.8, "mod"), steps=24, pause=150)
    chord = [q for q in page.evaluate(NOTES_JS) if q["s"] == 4 and q["d"] == 4]
    m = {q["p"]: q["m"] for q in chord}
    check("mod lane: the stroke shapes only the selected note's slide",
          m.get(60) and abs(curve(m[60], 0.2) + 0.5) < 0.05 and abs(curve(m[60], 3.8) - 0.8) < 0.05 and all(m[k] is None for k in (41, 57, 64)),
          json.dumps({k: (len(v) if v else None) for k, v in m.items()}))
    page.screenshot(path=str(SHOTS / "roll_phone_3_mod_lane.png"))

    # Bend lane, one selected note, +1 semitone
    page.click("[data-lane=bend]")
    r.view(x0=8.5, ppb=40, top=82, rowH=14)
    x, y = r.xy(9.5, 76)
    r.tap(*r.xy(9.5, 80))
    r.tap(x, y)
    sel = page.evaluate(SEL_JS)
    tgt = find(page.evaluate(NOTES_JS), s=9, p=76)[0]
    xa, _ = r.xy(9.0, 76)
    xb, _ = r.xy(10.0, 76)
    r.drag(xa, r.lane_y(0.98, "bend"), xb, r.lane_y(1.03, "bend"), steps=16, pause=150)
    tgt = find(page.evaluate(NOTES_JS), s=9, p=76)[0]
    check("bend lane: a selected note's bend snaps to whole semitones", sel == [tgt["id"]] and tgt["b"] and abs(curve(tgt["b"], 0.5) - 1) < 1e-6,
          f"sel ok={sel == [tgt['id']]} b={tgt['b']}")
    page.click("#laneReset")
    tgt = find(page.evaluate(NOTES_JS), s=9, p=76)[0]
    others = [q for q in page.evaluate(NOTES_JS) if q["b"]]
    check("lane reset clears just the selected note", tgt["b"] is None and len(others) >= 3, f"{len(others)} notes keep bends")

    # Velocity lane with nothing selected: a sweep sets every note it passes
    page.click("[data-lane=vel]")
    r.view(x0=-0.2, ppb=40, top=82, rowH=10)
    r.tap(*r.xy(3, 80))  # empty tap with Select clears the selection
    xa, _ = r.xy(-0.1, 60)
    xb, _ = r.xy(3.5, 60)
    r.drag(xa, r.lane_y(0.3, "vel"), xb, r.lane_y(0.3, "vel"), steps=20, pause=150)
    notes = page.evaluate(NOTES_JS)
    swept = [q for q in notes if q["s"] < 3.6]
    rest = [q for q in notes if q["s"] >= 4]
    check("velocity lane: a sweep sets the notes it crosses", swept and all(abs(q["v"] - 0.3) < 0.03 for q in swept) and all(q["v"] > 0.5 for q in rest),
          f"{len(swept)} swept, others {sorted(set(round(q['v'], 2) for q in rest))}")

    # Folding the lane gives the grid its height
    gb0 = r.geom()["gridB"]
    page.click("[data-lane=vel]")
    page.wait_for_timeout(100)
    g = r.geom()
    folded = page.evaluate("() => ({ open: window.__twoop.rollUi.laneOpen, reset: document.getElementById('laneReset').hidden, pressed: [...document.querySelectorAll('[data-lane]')].filter(b => b.getAttribute('aria-pressed') === 'true').length })")
    check("lane: tapping the open tab folds the lane away", not folded["open"] and folded["reset"] and folded["pressed"] == 0 and g["gridB"] > gb0 + 40 and g["laneT"] == g["H"],
          f"gridB {gb0}->{g['gridB']} {json.dumps(folded)}")
    page.screenshot(path=str(SHOTS / "roll_phone_3b_lane_folded.png"))
    page.click("[data-lane=bend]")
    page.wait_for_timeout(100)
    g = r.geom()
    check("lane: tapping a tab opens it again", page.evaluate("() => window.__twoop.rollUi.laneOpen && window.__twoop.rollUi.lane === 'bend'") and g["gridB"] == gb0, f"gridB {g['gridB']}")
    page.click("[data-lane=vel]")

    # Recording from the keyboard in split view, with continuous glide
    page.click("#rKeys")
    page.wait_for_timeout(600)
    split = page.evaluate("() => ({ view: window.__twoop.roll.view, bed: document.querySelector('.bed').getBoundingClientRect().height, roll: document.getElementById('roll').getBoundingClientRect().height })")
    check("split view shows the roll above the keyboard", split["view"] == "split" and split["bed"] > 200 and split["roll"] > 300, json.dumps(split))
    page.evaluate("() => { Object.assign(window.__twoop.kb, { xPitch: 'round', xRetrig: false }); window.__twoop.syncKeys && window.__twoop.syncKeys(); }")
    key = page.evaluate("""() => { const L = window.__twoop.layout; const r = L.rows[L.rows.length - 1];
        const a = r.whites[1], b = r.whites[3]; return { x0: a.x + a.w / 2, x1: b.x + b.w / 2, y: a.y + a.h * 0.8, n0: a.note, n1: b.note }; }""")
    count0 = len(page.evaluate(NOTES_JS))
    page.click("#rRec")
    page.wait_for_timeout(350)
    kbox = page.locator("#kb").bounding_box()
    t0 = time.time()
    r.touch("touchStart", [(key["x0"], key["y"], 7)], kbox)
    page.wait_for_timeout(300)
    for i in range(1, 21):
        r.touch("touchMove", [(key["x0"] + (key["x1"] - key["x0"]) * i / 20, key["y"], 7)], kbox)
        page.wait_for_timeout(15)
    page.wait_for_timeout(250)
    page.screenshot(path=str(SHOTS / "roll_phone_4_recording.png"))
    r.touch("touchEnd", [], kbox)
    held = (time.time() - t0) * 2  # beats at 120 BPM
    page.wait_for_timeout(150)
    page.click("#rPlay")
    page.wait_for_timeout(150)
    notes = page.evaluate(NOTES_JS)
    new = notes[count0:]
    rn = new[0] if len(new) == 1 else None
    want = key["n1"] - key["n0"]
    check("record: a held, gliding note lands in the roll with its bend",
          rn and rn["p"] == key["n0"] and rn["b"] and abs(rn["b"][-1][1] - want) < 0.05 and abs(rn["d"] - held) < 0.5,
          json.dumps(rn and {"p": rn["p"], "d": round(rn["d"], 2), "held": round(held, 2), "bend_end": rn["b"] and rn["b"][-1][1], "points": rn["b"] and len(rn["b"]), "want": want}))
    check("record: transport and recording stop together", not page.evaluate("() => window.__twoop.roll.playing || window.__twoop.roll.rec"))
    page.click("#rUndo")
    check("record: one undo removes the take", len(page.evaluate(NOTES_JS)) == count0)

    # Step-legato recording keeps steps as steps
    page.evaluate("() => { Object.assign(window.__twoop.kb, { xPitch: 'step', xRetrig: false }); }")
    page.click("#rRec")
    page.wait_for_timeout(300)
    r.touch("touchStart", [(key["x0"], key["y"], 8)], kbox)
    page.wait_for_timeout(300)
    for i in range(1, 11):
        r.touch("touchMove", [(key["x0"] + (key["x1"] - key["x0"]) * i / 10, key["y"], 8)], kbox)
        page.wait_for_timeout(20)
    page.wait_for_timeout(300)
    r.touch("touchEnd", [], kbox)
    page.wait_for_timeout(120)
    page.click("#rPlay")
    notes = page.evaluate(NOTES_JS)
    rn = notes[-1] if len(notes) == count0 + 1 else None
    vals = sorted(set(round(q[1], 3) for q in rn["b"])) if rn and rn["b"] else []
    check("record: legato steps stay whole semitones", rn and rn["b"] and all(abs(v - round(v)) < 1e-6 for v in vals) and vals[-1] == want,
          f"values {vals}")
    page.click("#rUndo")

    # The loop keeps playing behind the full keyboard; the roll button shows it
    page.click("#rPlay")
    page.wait_for_timeout(200)
    page.click("#rClose")
    page.wait_for_timeout(400)
    st = page.evaluate("() => ({ view: window.__twoop.roll.view, fabs: !document.getElementById('fabs').hidden, live: document.getElementById('fabRoll').classList.contains('live'), playing: window.__twoop.roll.playing })")
    check("closing the roll leaves the loop playing, flagged on the roll button", st["view"] == "keys" and st["fabs"] and st["live"] and st["playing"], json.dumps(st))
    page.screenshot(path=str(SHOTS / "roll_phone_5_keys_live.png"))
    page.click("#fabRoll")
    page.wait_for_timeout(300)
    page.click("#rPlay")

    # Toolbar values
    page.evaluate(SPY_JS)
    page.click("#rBars")
    bars = page.evaluate("() => window.__twoop.song.bars")
    seq = [m for m in page.evaluate("() => window.__msgs") if m["t"] == "seq"]
    check("bars button cycles the loop length", bars == 8 and seq and seq[-1]["len"] == 32, f"bars={bars}")
    page.click("#rBars"); page.click("#rBars"); page.click("#rBars"); page.click("#rBars")
    check("bars cycle wraps back to 4", page.evaluate("() => window.__twoop.song.bars") == 4)
    bb = page.locator("#rBpm").bounding_box()
    page.evaluate(SPY_JS)
    r.touch("touchStart", [(bb["x"] + bb["width"] / 2, bb["y"] + bb["height"] / 2, 3)], {"x": 0, "y": 0})
    for i in range(1, 11):
        r.touch("touchMove", [(bb["x"] + bb["width"] / 2, bb["y"] + bb["height"] / 2 - 4 * i, 3)], {"x": 0, "y": 0})
        page.wait_for_timeout(10)
    r.touch("touchEnd", [], {"x": 0, "y": 0})
    page.wait_for_timeout(80)
    bpm = page.evaluate("() => window.__twoop.song.bpm")
    tempo = [m for m in page.evaluate("() => window.__msgs") if m["t"] == "tempo"]
    check("tempo: dragging up on the BPM raises it", bpm == 130 and tempo and tempo[-1]["bpm"] == 130, f"bpm={bpm}")

    # Persistence
    page.wait_for_timeout(700)
    before = page.evaluate(NOTES_JS)
    page.reload()
    page.wait_for_timeout(500)
    page.click("#startBtn")
    page.wait_for_function("() => window.__twoop && window.__twoop.audio.send", timeout=8000)
    after = page.evaluate(NOTES_JS)
    same = len(before) == len(after) and all(a["s"] == b["s"] and a["p"] == b["p"] and a["b"] == b["b"] and a["m"] == b["m"] for a, b in zip(before, after))
    check("pattern, bends and slides survive a reload", same and page.evaluate("() => window.__twoop.song.bpm") == 130, f"{len(before)} vs {len(after)}")
    page.click("#fabRoll")
    page.wait_for_timeout(400)
    sc = page.evaluate("() => [document.scrollingElement.scrollTop, document.scrollingElement.scrollHeight, innerHeight]")
    check("phone: page does not scroll", sc[0] == 0 and sc[1] <= sc[2] + 1, str(sc))
    check("phone: no console errors", not errors, "; ".join(errors[:3]))
    browser.close()


def landscape(p):
    browser, ctx, page, errors = launch(p, 844, 390, True, "dark")
    page.click("#fabRoll")
    page.wait_for_timeout(500)
    r = Roll(page, ctx)
    g = r.geom()
    tb = page.evaluate("() => new Set([...document.querySelectorAll('.rtools button')].map(e => Math.round(e.getBoundingClientRect().top))).size")
    check("landscape phone: one toolbar row, roll full screen", tb == 1 and g["view"] == "roll", f"rows={tb} view={g['view']}")
    check("landscape phone: the lane starts folded so the grid gets the height", g["laneT"] == g["H"] and g["gridB"] == g["H"] - 36, f"gridB={g['gridB']} H={g['H']}")
    page.click("[data-lane=mod]")
    page.wait_for_timeout(120)
    g2 = r.geom()
    check("landscape phone: a lane tab opens the lane", g2["laneT"] < g2["H"] - 50 and page.evaluate("() => window.__twoop.rollUi.lane") == "mod", f"laneT={g2['laneT']}")
    page.click("[data-lane=mod]")
    page.click("#rPlay")
    page.wait_for_timeout(900)
    page.screenshot(path=str(SHOTS / "roll_land_dark.png"))
    page.click("#rPlay")
    check("landscape: no console errors", not errors, "; ".join(errors[:3]))
    browser.close()


def desktop(p):
    browser, ctx, page, errors = launch(p, 1280, 800, False, "dark")
    page.click("#fabRoll")
    page.wait_for_timeout(500)
    r = Roll(page, ctx)
    g = r.geom()
    check("desktop: roll opens split above the keyboard", g["view"] == "split", g["view"])
    box = r.box()

    def mxy(b, pch):
        x, y = r.xy(b, pch)
        return box["x"] + x, box["y"] + y

    page.click("#rNew")
    r.view(x0=0, ppb=60, top=74, rowH=12)
    page.mouse.click(*mxy(2.3, 62))
    notes = page.evaluate(NOTES_JS)
    check("mouse: click adds a note", find(notes, s=2.25, p=62), json.dumps(notes))
    page.mouse.move(*mxy(4.05, 65))
    page.mouse.down()
    page.mouse.move(*mxy(5.0, 65), steps=8)
    page.mouse.move(*mxy(5.95, 65), steps=8)
    page.mouse.up()
    notes = page.evaluate(NOTES_JS)
    check("mouse: drag draws a long note", find(notes, s=4, p=65, d=2), json.dumps(notes))
    page.keyboard.press("Control+a")
    check("keys: Ctrl+A selects every note", len(page.evaluate(SEL_JS)) == 2)
    page.keyboard.press("ArrowUp")
    page.keyboard.press("ArrowRight")
    notes = page.evaluate(NOTES_JS)
    check("keys: arrows nudge the selection", find(notes, s=2.5, p=63) and find(notes, s=4.25, p=66), json.dumps(notes))
    page.keyboard.press("Delete")
    n_del = len(page.evaluate(NOTES_JS))
    page.keyboard.press("Control+z")
    n_undo = len(page.evaluate(NOTES_JS))
    check("keys: Delete removes the selection, Ctrl+Z restores it", (n_del, n_undo) == (0, 2), str((n_del, n_undo)))

    ppb0 = r.geom()["ppb"]
    page.mouse.move(*mxy(3, 60))
    page.keyboard.down("Control")
    page.mouse.wheel(0, -120)
    page.keyboard.up("Control")
    page.wait_for_timeout(100)
    ppb1 = r.geom()["ppb"]
    check("wheel: Ctrl+wheel zooms time", ppb1 > ppb0 * 1.3, f"{ppb0:.0f}->{ppb1:.0f}")

    # Space plays and stops even right after clicking a toolbar button
    page.click("#rMetro")
    page.keyboard.press("Space")
    page.wait_for_timeout(300)
    on = page.evaluate("() => window.__twoop.roll.playing")
    metro = page.evaluate("() => window.__twoop.song.metro")
    page.keyboard.press("Space")
    page.wait_for_timeout(100)
    off = page.evaluate("() => window.__twoop.roll.playing")
    check("Space plays and stops, without re-pressing the focused button", on and not off and metro, f"on={on} off={off} metro={metro}")
    page.click("#rMetro")

    # Record from the computer keyboard
    page.click("#rRec")
    page.wait_for_timeout(300)
    page.keyboard.down("z")
    page.wait_for_timeout(500)
    page.keyboard.up("z")
    page.wait_for_timeout(100)
    page.keyboard.press("Space")
    notes = page.evaluate(NOTES_JS)
    rec = [q for q in notes if q["d"] < 3 and q["p"] % 12 == 0 and q["v"] == 0.8]
    check("record: QWERTY notes land in the roll", len(notes) == 3 and rec and 0.6 < rec[-1]["d"] < 1.5, json.dumps(notes[-1:]))
    if rec:
        g = r.geom()
        yr = r.xy(0, rec[-1]["p"])[1]
        check("record: the view scrolls to show what is being recorded", g["gridT"] <= yr <= g["gridB"], f"row y={yr:.0f} in {g['gridT']}..{g['gridB']}")
    page.screenshot(path=str(SHOTS / "roll_desktop_dark.png"))
    sc = page.evaluate("() => [document.scrollingElement.scrollTop, document.scrollingElement.scrollHeight, innerHeight]")
    check("desktop: page does not scroll", sc[0] == 0 and sc[1] <= sc[2] + 1, str(sc))
    check("desktop: no console errors", not errors, "; ".join(errors[:3]))
    browser.close()


def tablet(p):
    for w, h in ((768, 1024), (1024, 768), (667, 375)):
        browser, ctx, page, errors = launch(p, w, h, True, "light")
        page.click("#fabRoll")
        page.wait_for_timeout(500)
        tb = page.evaluate("""() => { const b = [...document.querySelectorAll('.rtools button')].map(e => e.getBoundingClientRect());
            const t = document.querySelector('.rtools').getBoundingClientRect();
            return { rows: new Set(b.map(r => Math.round(r.top))).size, right: Math.max(...b.map(r => r.right)), tr: t.right }; }""")
        view = page.evaluate("() => window.__twoop.roll.view")
        page.screenshot(path=str(SHOTS / f"roll_tablet_{w}x{h}.png"))
        want_view, want_rows = ("roll", 1) if h < 500 else ("split", 2 if w < 800 else 1)
        check(f"{w}x{h}: {want_view} view, toolbar in {want_rows} row(s)", view == want_view and tb["rows"] == want_rows and tb["right"] <= tb["tr"] + 0.5, f"{view} {json.dumps(tb)}")
        check(f"{w}x{h}: no console errors", not errors, "; ".join(errors[:3]))
        browser.close()


def light_desktop_split(p):
    browser, ctx, page, errors = launch(p, 1280, 800, False, "light")
    page.click("#fabRoll")
    page.wait_for_timeout(500)
    page.click("#rPlay")
    page.wait_for_timeout(1100)
    page.screenshot(path=str(SHOTS / "roll_desktop_light.png"))
    page.click("#rPanel")
    page.wait_for_timeout(400)
    page.screenshot(path=str(SHOTS / "roll_desktop_light_panel.png"))
    w = page.evaluate("() => window.__twoop.roll.W")
    rows = page.evaluate("() => new Set([...document.querySelectorAll('.rtools button')].map(e => Math.round(e.getBoundingClientRect().top))).size")
    check("desktop with panel open: roll still lays out", w > 500 and rows <= 2, f"W={w} rows={rows}")
    page.click("#rPlay")
    check("desktop light: no console errors", not errors, "; ".join(errors[:3]))
    browser.close()


try:
    with sync_playwright() as pw:
        phone(pw)
        landscape(pw)
        desktop(pw)
        tablet(pw)
        light_desktop_split(pw)
finally:
    server.terminate()

bad = [r for r in results if not r[1]]
print(f"\n{len(results) - len(bad)}/{len(results)} checks passed")
sys.exit(1 if bad else 0)
