"""Headless check of the keyboard page: layouts, gestures, modulation, arpeggiator, audio, fallbacks."""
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
PORT = 8765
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
    print(("PASS " if ok else "FAIL ") + name + (f"  [{detail}]" if detail else ""))


RMS_JS = """() => { const a = window.__twoop.audio.an; const b = new Float32Array(2048);
  a.getFloatTimeDomainData(b); let s = 0; for (const x of b) s += x * x; return Math.sqrt(s / b.length); }"""

# Every key must be found by hit-testing at a point inside its visible part; strides must be isomorphic.
HIT_JS = """() => {
  const L = window.__twoop.layout; let bad = 0, n = 0, iso = 0, isoBad = 0; const fails = [];
  for (const k of L.keys) {
    let x, y;
    const vx0 = Math.max(k.x, 0), vx1 = Math.min(k.x + k.w, L.W);
    if (vx1 - vx0 < 2) continue;
    if (k.kind === 'white') {
      x = (vx0 + vx1) / 2; y = k.y + k.h * 0.85;
    } else if (k.kind === 'black') { x = (vx0 + vx1) / 2; y = k.y + k.h / 2; }
    else { x = k.cx; y = k.cy; }
    n++; const h = L.hit(x, y); if (h !== k) { bad++; if (fails.length < 3) fails.push([k.note, h && h.note]); }
  }
  if (L.type === 'hex') {
    const c = window.__twoop.kb.hex, S3 = Math.sqrt(3);
    const nb = L.pointy
      ? [[S3, 0, c.colStride], [S3 / 2, -1.5, c.rowStride], [-S3 / 2, -1.5, c.rowStride - c.colStride]]
      : [[0, -S3, c.rowStride], [1.5, -S3 / 2, c.colStride], [-1.5, -S3 / 2, c.rowStride - c.colStride]];
    for (const k of L.keys) for (const [dx, dy, want] of nb) {
      const t = L.hit(L.ox + (k.ux + dx) * L.sx, L.oy + (k.uy + dy) * L.sy);
      if (t) { iso++; if (t.note - k.note !== want) isoBad++; }
    }
  }
  if (L.type === 'grid') {
    const c = window.__twoop.kb.grid;
    for (const k of L.keys) {
      const r = L.hit(k.x + k.w * 1.5, k.y + k.h / 2), u = L.hit(k.x + k.w / 2, k.y - k.h / 2);
      if (r && r !== k) { iso++; if (r.note - k.note !== c.colStride) isoBad++; }
      if (k.y - k.h / 2 > 0 && u && u !== k) { iso++; if (u.note - k.note !== c.rowStride) isoBad++; }
    }
  }
  return { n, bad, iso, isoBad, type: L.type, fails };
}"""

# Record every message the page sends to the engine.
SPY_JS = """() => { const a = window.__twoop.audio; if (!a.__s) { a.__s = a.send; a.send = (m) => { window.__msgs.push(m); a.__s(m); }; } window.__msgs = []; }"""
MSGS_JS = "() => window.__msgs"


def phone(p):
    browser = p.chromium.launch(args=["--autoplay-policy=no-user-gesture-required"])
    ctx = browser.new_context(viewport={"width": 390, "height": 844}, device_scale_factor=2,
                              is_mobile=True, has_touch=True, color_scheme="light")
    fonts.setup(ctx)
    page = ctx.new_page()
    errors = []
    page.on("console", lambda m: errors.append(m.text) if m.type == "error" else None)
    page.on("pageerror", lambda e: errors.append(str(e)))
    page.goto(URL)
    page.wait_for_timeout(600)
    page.screenshot(path=str(SHOTS / "phone_1_gate.png"))
    page.click("#startBtn")
    page.wait_for_function("() => window.__twoop && window.__twoop.audio.send", timeout=8000)
    check("phone: engine loads as AudioWorklet", page.evaluate("() => window.__twoop.audio.kind") == "worklet")
    check("phone: audio context running", page.evaluate("() => window.__twoop.audio.ctx.state") == "running")
    h = page.evaluate(HIT_JS)
    check("phone piano: every key hit-tests to itself", h["bad"] == 0, json.dumps(h))

    cdp = ctx.new_cdp_session(page)
    box = page.locator("#kb").bounding_box()

    def touch(kind_, pts):
        cdp.send("Input.dispatchTouchEvent", {"type": kind_, "touchPoints": [
            {"x": box["x"] + x, "y": box["y"] + y, "id": i, "radiusX": 4, "radiusY": 4, "force": 1} for (x, y, i) in pts]})

    def slide(x0, y0, x1, y1, steps=30, tid=5):
        touch("touchStart", [(x0, y0, tid)])
        for i in range(1, steps + 1):
            touch("touchMove", [(x0 + (x1 - x0) * i / steps, y0 + (y1 - y0) * i / steps, tid)])
            page.wait_for_timeout(6)
        touch("touchEnd", [])
        page.wait_for_timeout(60)

    def kbset(**kw):
        page.evaluate("(kw) => { Object.assign(window.__twoop.kb, kw); }", kw)

    lay = page.evaluate("""() => { const L = window.__twoop.layout;
        const w = L.rows[0].whites[0], b = L.rows[1].blacks[1];
        return { w: [w.x + w.w / 2, w.y + w.h * 0.8, w.note], b: [b.x + b.w / 2, b.y + b.h * 0.5, b.note] }; }""")
    touch("touchStart", [(lay["w"][0], lay["w"][1], 1)])
    touch("touchStart", [(lay["w"][0], lay["w"][1], 1), (lay["b"][0], lay["b"][1], 2)])
    page.wait_for_timeout(350)
    rms = page.evaluate(RMS_JS)
    check("phone: two touches make sound", rms > 0.01, f"rms={rms:.4f}")
    page.wait_for_timeout(200)
    page.screenshot(path=str(SHOTS / "phone_2_piano_two_touches.png"))
    check("phone: worklet reports 2 voices", page.evaluate("() => window.__twoop.audio.count()") == 2)
    touch("touchEnd", [])
    page.wait_for_timeout(100)

    row = page.evaluate("""() => { const r = window.__twoop.layout.rows[0];
        return { y: r.keysTop + r.keysH * 0.85, x1: window.__twoop.layout.W - 4, n: r.whites.length, notes: r.whites.map(k => k.note) }; }""")
    page.evaluate(SPY_JS)

    # Sideways, default: every white key retriggers.
    slide(4, row["y"], row["x1"], row["y"], 40)
    ons = [m["n"] for m in page.evaluate(MSGS_JS) if m["t"] == "on"]
    check("sideways retrigger: each white key starts a note", ons == row["notes"], str(ons))

    # Sideways legato: one note, pitch steps by 'n' messages.
    kbset(xRetrig=False, xPitch="step")
    page.evaluate(SPY_JS)
    slide(4, row["y"], row["x1"], row["y"], 40)
    m = page.evaluate(MSGS_JS)
    ons = [x for x in m if x["t"] == "on"]
    ns = [x["n"] for x in m if x["t"] == "n"]
    check("sideways legato: one attack, pitch steps to each key", len(ons) == 1 and ns == row["notes"][1:], f"on={len(ons)} n={ns}")

    # Glides along a row of white keys (C, D, E on the first row).
    ws = page.evaluate("() => window.__twoop.layout.rows[0].whites.slice(0, 3).map(k => [k.x + k.w / 2, k.w, k.note])")
    (c0, w0, n0), (c1, w1, n1), (c2, w2, n2) = ws
    y0 = row["y"]
    step = n1 - n0

    def glide(points, tid):
        """Touch at points[0], move through the rest; the bend in force after each move, and the attacks."""
        page.evaluate(SPY_JS)
        touch("touchStart", [(points[0], y0, tid)])
        out = []
        for x in points[1:]:
            touch("touchMove", [(x, y0, tid)])
            bs = [m["b"] for m in page.evaluate(MSGS_JS) if m["t"] == "b"]
            out.append(round(bs[-1], 3) if bs else 0.0)
        touch("touchEnd", [])
        page.wait_for_timeout(60)
        return out, [m for m in page.evaluate(MSGS_JS) if m["t"] == "on"]

    # Rounded glide: the middle half of each key holds its pitch; the pitch glides between keys.
    kbset(xRetrig=False, xPitch="round", xTune=True)
    bends, ons = glide([c0, c0 + 0.2 * w0, (c0 + c1) / 2, c1], 11)
    check("rounded glide: holds on the middle of a key, glides between, lands on the next key",
          len(ons) == 1 and bends[0] == 0 and abs(bends[1] - step / 2) < 0.1 and abs(bends[2] - step) < 0.02, f"{bends}, {len(ons)} attack(s)")

    # Continuous glide: the pitch is linear between key centres.
    kbset(xPitch="cont")
    bends, ons = glide([c0, c0 + 0.25 * (c1 - c0), c1, (c1 + c2) / 2], 12)
    want = [0.25 * step, step, step + 0.5 * (n2 - n1)]
    check("continuous glide: pitch follows the finger linearly between key centres",
          len(ons) == 1 and all(abs(b - w) < 0.03 for b, w in zip(bends, want)), f"{bends} want {want}")

    # Start in tune: an off-centre touch starts on its key's pitch and tracks the finger after a key's width.
    xs = c0 + 0.3 * (c1 - c0)
    page.evaluate(SPY_JS)
    touch("touchStart", [(xs, y0, 13)])
    on_b = [m for m in page.evaluate(MSGS_JS) if m["t"] == "on"][0]["b"]
    touch("touchMove", [(xs + 1.05 * (c1 - c0), y0, 13)])
    bs = [m["b"] for m in page.evaluate(MSGS_JS) if m["t"] == "b"]
    touch("touchEnd", [])
    page.wait_for_timeout(60)
    tracked = step + 0.35 * (n2 - n1)
    kbset(xTune=False)
    page.evaluate(SPY_JS)
    touch("touchStart", [(xs, y0, 14)])
    off_b = [m for m in page.evaluate(MSGS_JS) if m["t"] == "on"][0]["b"]
    touch("touchEnd", [])
    page.wait_for_timeout(60)
    check("start in tune: starts on pitch, then tracks the finger; off: starts where the finger lands",
          on_b == 0 and bs and abs(bs[-1] - tracked) < 0.05 and abs(off_b - 0.3 * step) < 0.03,
          f"on {on_b}, after a key {bs[-1] if bs else None} (want {tracked:.2f}); off: on {off_b}")
    kbset(xTune=True, xPitch="step", xRetrig=True)

    # Up and down: by default a finger crossing into another row starts that row's note;
    # with row retrigger off it stays on its note and the whole height is one slide.
    r1y = page.evaluate("() => { const r = window.__twoop.layout.rows[1]; return r.keysTop + r.keysH * 0.85; }")
    H = box["height"]

    def vertical(tid):
        page.evaluate(SPY_JS)
        touch("touchStart", [(c0, y0, tid)])
        for i in range(1, 21):
            touch("touchMove", [(c0, y0 + (r1y - y0) * i / 20, tid)])
        m = page.evaluate(MSGS_JS)
        touch("touchEnd", [])
        page.wait_for_timeout(60)
        return [x for x in m if x["t"] == "on"], [x["e"] for x in m if x["t"] == "x"]

    ons, _ = vertical(15)
    check("rows retrigger: sliding into the next row plays its note", len(ons) == 2 and abs(ons[1]["n"] - ons[0]["n"]) == 12, str([o["n"] for o in ons]))
    kbset(yRetrig=False)
    ons, es = vertical(16)
    want = max(-1, min(1, -(r1y - y0) / (H * 0.5)))
    check("rows locked: one note, the slide spans the keyboard", len(ons) == 1 and es and abs(es[-1] - want) < 0.02, f"{len(ons)} attack(s), slide {es[-1] if es else None} want {want:.2f}")

    # Slide measured from the bottom of the key.
    kbset(yRetrig=True, yFrom="bottom")
    k0 = page.evaluate("() => { const k = window.__twoop.layout.rows[0].whites[0]; return [k.x + k.w / 2, k.y + k.h * 0.25]; }")
    page.evaluate(SPY_JS)
    touch("touchStart", [(k0[0], k0[1], 17)])
    on = [m for m in page.evaluate(MSGS_JS) if m["t"] == "on"][0]
    touch("touchEnd", [])
    check("slide from bottom: touch at 75% height starts at 0.75", abs(on["e"] - 0.75) < 0.02, str(on["e"]))
    kbset(yFrom="touch", yRetrig=True)
    page.wait_for_timeout(1500)
    check("phone: key glow clears after release", page.evaluate("() => window.__twoop.vis.size") == 0)

    # Piano rows without white-key snapping start exactly on their stride.
    page.evaluate("""() => { const t = window.__twoop; Object.assign(t.kb.piano, { snap: false, rowStride: 5, base: 49, cols: 7, rows: 3 }); }""")
    page.click("#fab")
    page.click("#tab-keys")
    page.click("#pane-keys .stp:nth-of-type(1) button:nth-of-type(2)")  # rows + then back, forces a rebuild
    page.click("#pane-keys .stp:nth-of-type(1) button:nth-of-type(1)")
    page.wait_for_timeout(200)
    starts = page.evaluate("""() => { const L = window.__twoop.layout; return L.rows.map((r) => {
        const k = L.keys.filter((k) => k.row === r.r && Math.abs(k.x) < 0.5).map((k) => k.note); return k; }); }""")
    check("snap off: rows start on C♯3, F♯3, B3 at the left edge", [s for s in starts] == [[49], [54], [59]], json.dumps(starts))
    h = page.evaluate(HIT_JS)
    check("snap off: every key hit-tests to itself", h["bad"] == 0, json.dumps(h))
    page.screenshot(path=str(SHOTS / "phone_3_snap_off_keys.png"))
    page.evaluate("""() => { Object.assign(window.__twoop.kb.piano, { snap: true, rowStride: 12, base: 48 }); }""")

    # Grid and hex
    page.click("#closeBtn")
    page.wait_for_timeout(300)
    box = page.locator("#kb").bounding_box()
    for lay in ("grid", "hex"):
        page.evaluate("(l) => { const t = window.__twoop; t.kb.layout = l; t.kbChanged(); }", lay)
        page.wait_for_timeout(250)
        h = page.evaluate(HIT_JS)
        check(f"phone {lay}: every key hit-tests to itself, strides are isomorphic", h["bad"] == 0 and h["iso"] > 10 and h["isoBad"] == 0, json.dumps(h))
        page.screenshot(path=str(SHOTS / f"phone_4_{lay}.png"))

    # Hex, continuous glide: one note glides along a row and lands on the fourth key.
    kbset(xPitch="cont", xRetrig=False)
    seg = page.evaluate("""() => { const L = window.__twoop.layout;
        for (const segs of L.rowSegs) {
          const s = segs.filter((q) => (q.a + q.b) / 2 > 6 && (q.a + q.b) / 2 < L.W - 6);
          if (s.length >= 4) return s.slice(0, 4).map((q) => [(q.a + q.b) / 2, q.key.cy, q.note]);
        } return null; }""")
    page.evaluate(SPY_JS)
    touch("touchStart", [(seg[0][0], seg[0][1], 18)])
    for i in range(1, 31):
        touch("touchMove", [(seg[0][0] + (seg[3][0] - seg[0][0]) * i / 30, seg[0][1], 18)])
    m = page.evaluate(MSGS_JS)
    touch("touchEnd", [])
    page.wait_for_timeout(60)
    bs = [x["b"] for x in m if x["t"] == "b"]
    ons = [x for x in m if x["t"] == "on"]
    check("hex continuous glide: lands exactly on the fourth key of the row", len(ons) == 1 and bs and abs(bs[-1] - (seg[3][2] - seg[0][2])) < 0.01,
          f"bend {bs[-1] if bs else None}, want {seg[3][2] - seg[0][2]}")
    kbset(xPitch="step", xRetrig=True)

    # Arpeggiator: 1/16 at 120 BPM over two held keys.
    page.evaluate("() => { const t = window.__twoop; t.kb.layout = 'piano'; t.kbChanged(); }")
    page.wait_for_timeout(250)
    ks = page.evaluate("() => window.__twoop.layout.rows[0].whites.slice(0, 3).map(k => [k.x + k.w / 2, k.y + k.h * 0.85, k.note])")
    page.evaluate("""() => { const t = window.__twoop;
        Object.assign(t.arp, { on: true, pat: 0, div: 3, oct: 1, gate: 0.5, swing: 0.5, latch: false }); t.sendArp();
        window.__a1 = [];
        t.audio.node.port.addEventListener('message', (e) => { const m = e.data;
          if (m && m.t === 'a1' && m.nid === undefined) window.__a1.push([performance.now(), m.n]); }); }""")
    touch("touchStart", [(ks[0][0], ks[0][1], 19), (ks[2][0], ks[2][1], 20)])
    page.wait_for_timeout(1300)
    touch("touchEnd", [])
    page.evaluate("() => { const t = window.__twoop; t.arp.on = false; t.sendArp(); }")
    a1 = page.evaluate("() => window.__a1")
    first = a1[0][0] if a1 else 0
    sec = [n for t, n in a1 if t - first < 1000 - 62]
    check("arp: 1/16 at 120 BPM plays eight steps a second, up through the held keys",
          len(sec) == 8 and all(n == (ks[0][2] if i % 2 == 0 else ks[2][2]) for i, n in enumerate(sec)), f"{len(sec)} steps: {sec}")
    page.wait_for_timeout(600)

    sc = page.evaluate("() => [document.scrollingElement.scrollTop, document.scrollingElement.scrollHeight, innerHeight]")
    check("phone: page does not scroll", sc[0] == 0 and sc[1] <= sc[2] + 1, str(sc))
    check("phone: no console errors", not errors, " | ".join(errors[:3]))
    browser.close()


def desktop(p):
    browser = p.chromium.launch(args=["--autoplay-policy=no-user-gesture-required"])
    ctx = browser.new_context(viewport={"width": 1280, "height": 800}, device_scale_factor=2, color_scheme="dark")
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
    h = page.evaluate(HIT_JS)
    check("desktop piano: every key hit-tests to itself", h["bad"] == 0 and h["n"] > 20, json.dumps(h))
    page.screenshot(path=str(SHOTS / "desktop_1_piano.png"))

    # Computer keyboard: the Z row starts on the C at or below the lowest key, the Q row an octave up.
    page.evaluate(SPY_JS)
    for k in ("z", "x", "q"):
        page.keyboard.down(k)
    page.wait_for_timeout(200)
    rms = page.evaluate(RMS_JS)
    for k in ("z", "x", "q"):
        page.keyboard.up(k)
    page.wait_for_timeout(100)
    m = page.evaluate(MSGS_JS)
    ons = [x["n"] for x in m if x["t"] == "on"]
    offs = [x for x in m if x["t"] == "off"]
    check("QWERTY: Z, X and Q play C, D and the C above", len(ons) == 3 and ons[0] % 12 == 0 and ons[1] == ons[0] + 2 and ons[2] == ons[0] + 12
          and len(offs) == 3 and rms > 0.01, f"notes {ons}, rms {rms:.3f}")

    # The Mod page's meter shows the slide of the finger (here the mouse) on a key.
    page.click("#fab")
    page.click("#tab-mod")
    page.wait_for_timeout(300)
    box = page.locator("#kb").bounding_box()
    key = page.evaluate("() => { const k = window.__twoop.layout.rows[0].whites[2]; return [k.x + k.w / 2, k.y + k.h * 0.8, k.h]; }")
    page.mouse.move(box["x"] + key[0], box["y"] + key[1])
    page.mouse.down()
    page.mouse.move(box["x"] + key[0], box["y"] + key[1] - key[2] * 0.3, steps=8)
    meter = page.evaluate("() => document.querySelector('.meter-row output').textContent")
    page.mouse.up()
    check("slide meter: sliding up 30% of a key reads +0.30", meter.startswith("+") and abs(float(meter[1:]) - 0.3) < 0.03, meter)

    # Hex layout, Harmonic table preset: hex columns, +4 up-right, +7 up.
    page.click("#tab-keys")
    page.evaluate("() => { const t = window.__twoop; t.kb.layout = 'hex'; t.kbChanged(); }")
    page.wait_for_timeout(250)
    page.get_by_role("button", name="Harmonic table").click()
    page.wait_for_timeout(300)
    hx = page.evaluate("() => window.__twoop.kb.hex")
    h = page.evaluate(HIT_JS)
    check("harmonic table: hex columns, +4 up-right, +7 up, isomorphic",
          hx["orient"] == "cols" and hx["colStride"] == 4 and hx["rowStride"] == 7 and h["bad"] == 0 and h["iso"] > 10 and h["isoBad"] == 0,
          f"{json.dumps(hx)} {json.dumps(h)}")
    page.screenshot(path=str(SHOTS / "desktop_2_harmonic_table.png"))
    check("desktop: no console errors", not errors, " | ".join(errors[:3]))
    browser.close()


def fallbacks(p):
    browser = p.chromium.launch(args=["--autoplay-policy=no-user-gesture-required"])
    ctx = browser.new_context(viewport={"width": 900, "height": 600})
    ctx.add_init_script("""URL.createObjectURL = () => { throw new Error('blocked'); };
      window.__mods = [];
      const orig = AudioWorklet.prototype.addModule;
      AudioWorklet.prototype.addModule = function (u, o) {
        const rec = { url: String(u).slice(0, 30) }; window.__mods.push(rec);
        return orig.call(this, u, o).then((v) => { rec.ok = true; return v; }, (e) => { rec.ok = false; throw e; });
      };""")
    page = ctx.new_page()
    page.goto(URL)
    page.click("#startBtn")
    page.wait_for_function("() => window.__twoop && window.__twoop.audio.send", timeout=10000)
    mods = page.evaluate("() => window.__mods")
    check("fallback: sibling worklet file used when blob is blocked",
          page.evaluate("() => window.__twoop.audio.kind") == "worklet" and any(m["url"] == "fm2op-worklet.js" and m.get("ok") for m in mods), json.dumps(mods))
    browser.close()
    browser = p.chromium.launch(args=["--autoplay-policy=no-user-gesture-required"])
    ctx = browser.new_context(viewport={"width": 900, "height": 600})
    ctx.add_init_script("delete window.AudioWorkletNode;")
    page = ctx.new_page()
    errors = []
    page.on("pageerror", lambda e: errors.append(str(e)))
    page.goto(URL)
    page.click("#startBtn")
    page.wait_for_function("() => window.__twoop && window.__twoop.audio.send", timeout=10000)
    kind = page.evaluate("() => window.__twoop.audio.kind")
    page.evaluate("() => { const t = window.__twoop; t.arp.on = true; t.sendArp(); }")
    box = page.locator("#kb").bounding_box()
    page.mouse.move(box["x"] + 100, box["y"] + box["height"] - 30)
    page.mouse.down()
    page.wait_for_timeout(700)
    rms = page.evaluate(RMS_JS)
    arpVis = page.evaluate("() => [...window.__twoop.vis.keys()].filter((id) => id < 0).length")
    page.mouse.up()
    check("fallback: script node engine sounds and arpeggiates", kind == "script" and rms > 0.005 and arpVis >= 1, f"{kind} rms={rms:.4f} arp glows={arpVis}")
    page.evaluate("() => { const t = window.__twoop; t.arp.on = false; t.sendArp(); }")
    page.click("#fabRoll")
    page.wait_for_timeout(300)
    page.click("#rPlay")
    page.wait_for_timeout(1200)
    st = page.evaluate("() => ({ b: window.__twoop.roll.posB, ids: window.__twoop.roll.playingIds.size })")
    rms = page.evaluate(RMS_JS)
    page.click("#rPlay")
    check("fallback: script node engine plays the piano roll", st["b"] > 1 and st["ids"] >= 3 and rms > 0.005, f"pos={st['b']:.2f} sounding={st['ids']} rms={rms:.4f}")
    check("fallback: no page errors", not errors, " | ".join(errors[:3]))
    browser.close()


try:
    with sync_playwright() as p:
        phone(p)
        desktop(p)
        fallbacks(p)
finally:
    server.terminate()

failed = [r for r in results if not r[1]]
print(f"\n{len(results) - len(failed)}/{len(results)} checks passed")
sys.exit(1 if failed else 0)
