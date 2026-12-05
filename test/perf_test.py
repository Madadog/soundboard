"""Battery-related behaviour: nothing animates when idle, the keyboard repaints exactly, audio sleeps
when idle and wakes on touch, the playhead runs on the compositor, messages are batched."""
import importlib.util
import json
import pathlib
import subprocess
import sys
import time

from playwright.sync_api import sync_playwright

ROOT = pathlib.Path(__file__).resolve().parent.parent
PORT = 8776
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


INIT = """
(() => {
  const c = window.__perf = { raf: 0, draws: 0, msgs: 0, wake: [] };
  const raf = window.requestAnimationFrame.bind(window);
  window.requestAnimationFrame = (fn) => raf((t) => { c.raf++; fn(t); });
  const P = CanvasRenderingContext2D.prototype;
  for (const k of ['fill', 'stroke', 'fillRect', 'strokeRect', 'fillText', 'drawImage']) {
    const f = P[k];
    P[k] = function (...a) { c.draws++; return f.apply(this, a); };
  }
  const pm = MessagePort.prototype.postMessage;
  MessagePort.prototype.postMessage = function (...a) { c.msgs++; return pm.apply(this, a); };
  // A stand-in screen wake lock that records requests and releases.
  const lock = () => { const l = { released: false, listeners: [], addEventListener(t, f) { this.listeners.push(f); },
    release() { this.released = true; c.wake.push('release'); this.listeners.forEach((f) => f()); return Promise.resolve(); } }; return l; };
  Object.defineProperty(navigator, 'wakeLock', { value: { request: () => { c.wake.push('request'); return Promise.resolve(lock()); } } });
})();
"""
RMS_JS = """() => { const a = window.__twoop.audio.an; const b = new Float32Array(2048);
  a.getFloatTimeDomainData(b); let s = 0; for (const x of b) s += x * x; return Math.sqrt(s / b.length); }"""
# Pixels where the visible keyboard differs from its resting image: [any visible difference, a clear one].
# Repainting a key clipped to its area can shift antialiasing on rounded corners by a few levels;
# a leftover glow differs by far more.
DIFF_JS = """() => { const t = window.__twoop, a = t.cv.getContext('2d').getImageData(0, 0, t.cv.width, t.cv.height).data,
  b = t.still.getContext('2d').getImageData(0, 0, t.still.width, t.still.height).data;
  let n = 0, big = 0; for (let i = 0; i < a.length; i += 4) { const d = Math.abs(a[i] - b[i]) + Math.abs(a[i + 1] - b[i + 1]) + Math.abs(a[i + 2] - b[i + 2]);
    if (d > 6) n++; if (d > 90) big++; }
  return [n, big, a.length / 4]; }"""


def counters(page):
    return page.evaluate("() => { const c = window.__perf; const r = { raf: c.raf, draws: c.draws, msgs: c.msgs }; c.raf = 0; c.draws = 0; c.msgs = 0; return r; }")


def run(p):
    browser = p.chromium.launch(args=["--autoplay-policy=no-user-gesture-required"])
    ctx = browser.new_context(viewport={"width": 390, "height": 844}, device_scale_factor=2, is_mobile=True, has_touch=True)
    fonts.setup(ctx)
    ctx.add_init_script(INIT)
    page = ctx.new_page()
    errors = []
    page.on("pageerror", lambda e: errors.append(str(e)))
    page.on("console", lambda m: errors.append(m.text) if m.type == "error" else None)
    page.goto(f"http://127.0.0.1:{PORT}/preview.html#debug")
    page.wait_for_timeout(400)
    page.click("#startBtn")
    page.wait_for_function("() => window.__twoop && window.__twoop.audio.send", timeout=8000)
    page.wait_for_timeout(600)
    cdp = ctx.new_cdp_session(page)
    box = page.locator("#kb").bounding_box()

    def touch(kind, pts, b=None):
        bb = b or box
        cdp.send("Input.dispatchTouchEvent", {"type": kind, "touchPoints": [
            {"x": bb["x"] + x, "y": bb["y"] + y, "id": i, "radiusX": 4, "radiusY": 4, "force": 1} for (x, y, i) in pts]})

    counters(page)
    page.wait_for_timeout(1500)
    c = counters(page)
    check("idle keyboard: no frames, no drawing, no messages", c["raf"] == 0 and c["draws"] == 0 and c["msgs"] == 0, json.dumps(c))

    # Glissando with three fingers, then let every glow fade: the canvas must match its resting image.
    for layout in ("piano", "grid", "hex"):
        page.evaluate("(l) => { window.__twoop.kb.layout = l; window.__twoop.kbChanged(); }", layout)
        page.wait_for_timeout(300)
        rows = page.evaluate("() => { const L = window.__twoop.layout; return L.type === 'piano' ? L.rows.map(r => r.keysTop + r.keysH * 0.8) : [...new Set(L.keys.map(k => Math.round(k.cy)))].slice(0, 3); }")
        ys = rows[:3]
        touch("touchStart", [(30, y, i + 1) for i, y in enumerate(ys)])
        for k in range(40):
            touch("touchMove", [(30 + (box["width"] - 60) * k / 39, y, i + 1) for i, y in enumerate(ys)])
            page.wait_for_timeout(12)
        page.wait_for_timeout(200)
        mid = page.evaluate(DIFF_JS)
        touch("touchEnd", [])
        page.wait_for_timeout(1800)
        n = page.evaluate(DIFF_JS)
        check(f"{layout}: glows paint while held, then the keyboard returns to its resting image", mid[1] > 500 and n[1] == 0 and n[0] < n[2] * 0.0005,
              f"{mid[1]} px lit while held; after: {n[1]} clearly different, {n[0]} antialiasing-level")
    page.evaluate("() => { window.__twoop.kb.layout = 'piano'; window.__twoop.kbChanged(); }")
    page.wait_for_timeout(300)

    # A held note: frames stop once its glow has settled.
    page.evaluate("() => { Object.assign(window.__twoop.synth, { cA: 0.01, cD: 0.3, cS: 0.7 }); }")
    y0 = page.evaluate("() => { const r = window.__twoop.layout.rows[0]; return r.keysTop + r.keysH * 0.8; }")
    touch("touchStart", [(60, y0, 1)])
    page.wait_for_timeout(700)
    counters(page)
    page.wait_for_timeout(1000)
    c = counters(page)
    touch("touchEnd", [])
    check("held note: no frames once its glow is steady", c["raf"] <= 1 and c["draws"] == 0, json.dumps(c))
    page.wait_for_timeout(1500)

    # Batching: one message per touch-move dispatch even with three fingers bending.
    page.evaluate("() => Object.assign(window.__twoop.kb, { xPitch: 'round', xRetrig: false })")
    rows = page.evaluate("() => window.__twoop.layout.rows.map(r => r.keysTop + r.keysH * 0.8)")
    touch("touchStart", [(40, y, i + 1) for i, y in enumerate(rows[:3])])
    counters(page)
    for k in range(30):
        touch("touchMove", [(40 + 7 * k + 3 * i, y, i + 1) for i, y in enumerate(rows[:3])])
        page.wait_for_timeout(16)
    c = counters(page)
    touch("touchEnd", [])
    check("three sliding fingers: at most one engine message per finger per move", 10 <= c["msgs"] <= 90, f"{c['msgs']} messages for 30 three-finger moves")
    page.wait_for_timeout(1500)

    # Scope: runs with sound, stops in silence.
    page.click("#fab")
    page.wait_for_timeout(400)
    box = page.locator("#kb").bounding_box()
    rows = page.evaluate("() => window.__twoop.layout.rows.map(r => r.keysTop + r.keysH * 0.8)")
    touch("touchStart", [(60, rows[0], 1)], box)
    page.wait_for_timeout(500)
    counters(page)
    page.wait_for_timeout(500)
    playing = counters(page)
    touch("touchEnd", [], box)
    page.wait_for_timeout(4500)
    counters(page)
    page.wait_for_timeout(1000)
    quiet = counters(page)
    check("scope animates with sound and stops in silence", playing["raf"] >= 20 and quiet["raf"] == 0, f"{playing['raf']} frames/s sounding, {quiet['raf']} silent")
    page.click("#closeBtn")
    page.wait_for_timeout(400)
    box = page.locator("#kb").bounding_box()
    rows = page.evaluate("() => window.__twoop.layout.rows.map(r => r.keysTop + r.keysH * 0.8)")

    # Roll playback: the playhead moves on the compositor, the canvas repaints only at note changes.
    page.click("#fabRoll")
    page.wait_for_timeout(500)
    page.click("#rPlay")
    page.wait_for_timeout(400)
    counters(page)
    page.wait_for_timeout(2000)
    c = counters(page)
    ph = page.evaluate("""() => { const r = window.__twoop.roll, e = document.getElementById('rPh');
        const m = new DOMMatrixReadOnly(getComputedStyle(e).transform);
        const L = r.posB + ((performance.now() - r.posT) / 1000) * window.__twoop.song.bpm / 60;
        const beat = ((L % 16) + 16) % 16;
        return { x: m.m41 + r.keysW, want: r.keysW + (beat - r.x0) * r.ppb, hidden: e.hidden, anims: e.getAnimations().length }; }""")
    check("roll playing: a compositor animation moves the playhead", ph["anims"] == 1 and not ph["hidden"] and abs(ph["x"] - ph["want"]) < 4, json.dumps(ph))
    check("roll playing: few frames, canvas repainted only when notes change", c["raf"] <= 20, f"{c['raf']} frames in 2 s")
    wake = page.evaluate("() => window.__perf.wake.slice()")
    page.click("#rPlay")
    page.wait_for_timeout(300)
    wake2 = page.evaluate("() => window.__perf.wake.slice()")
    check("screen kept awake only while the loop plays", wake == ["request"] and wake2 == ["request", "release"], f"{wake} -> {wake2}")
    page.click("#rClose")
    page.wait_for_timeout(300)

    # Audio sleeps after a quiet spell and wakes on the next touch.
    page.evaluate("() => window.__twoop.sleepIfIdle()")
    page.wait_for_timeout(300)
    st = page.evaluate("() => window.__twoop.audio.ctx.state")
    touch("touchStart", [(60, rows[0], 1)])
    page.wait_for_timeout(400)
    st2 = page.evaluate("() => window.__twoop.audio.ctx.state")
    rms = page.evaluate(RMS_JS)
    touch("touchEnd", [])
    check("audio sleeps when idle and a touch wakes it with sound", st == "suspended" and st2 == "running" and rms > 0.01, f"{st} -> {st2}, rms {rms:.3f}")
    page.wait_for_timeout(31500)
    st3 = page.evaluate("() => window.__twoop.audio.ctx.state")
    check("audio suspends by itself after 30 s of quiet", st3 == "suspended", st3)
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
