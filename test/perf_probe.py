"""Main-thread cost of common situations on a slowed-down CPU (roughly a mid-range phone).

Prints, per scenario: main-thread busy time per second, script time per second, animation
frames per second and canvas draw calls per frame. Run against dist/preview.html.
"""
import importlib.util
import json
import pathlib
import subprocess
import sys
import time

from playwright.sync_api import sync_playwright

ROOT = pathlib.Path(__file__).resolve().parent.parent
PORT = 8771
THROTTLE = float(sys.argv[1]) if len(sys.argv) > 1 else 4
server = subprocess.Popen([sys.executable, "-m", "http.server", str(PORT), "--bind", "127.0.0.1"],
                          cwd=ROOT / "dist", stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
time.sleep(0.8)
spec = importlib.util.spec_from_file_location("fonts", ROOT / "test" / "fonts_route.py")
fonts = importlib.util.module_from_spec(spec)
spec.loader.exec_module(fonts)

# Count animation frames, canvas draw calls and messages to the engine.
INIT = """
(() => {
  const c = window.__perf = { raf: 0, draws: 0, msgs: 0 };
  const raf = window.requestAnimationFrame.bind(window);
  window.requestAnimationFrame = (fn) => raf((t) => { c.raf++; fn(t); });
  const P = CanvasRenderingContext2D.prototype;
  for (const k of ['fill', 'stroke', 'fillRect', 'strokeRect', 'fillText', 'strokeText', 'drawImage', 'clearRect']) {
    const f = P[k];
    P[k] = function (...a) { c.draws++; return f.apply(this, a); };
  }
  const pm = MessagePort.prototype.postMessage;
  MessagePort.prototype.postMessage = function (...a) { c.msgs++; return pm.apply(this, a); };
})();
"""


def metrics(cdp):
    m = {x["name"]: x["value"] for x in cdp.send("Performance.getMetrics")["metrics"]}
    return m


def measure(page, cdp, secs, action=None):
    page.evaluate("() => { const c = window.__perf; c.raf = 0; c.draws = 0; c.msgs = 0; }")
    m0 = metrics(cdp)
    t0 = time.time()
    if action:
        action(secs)
    else:
        page.wait_for_timeout(int(secs * 1000))
    dt = time.time() - t0
    m1 = metrics(cdp)
    c = page.evaluate("() => window.__perf")
    task = (m1["TaskDuration"] - m0["TaskDuration"]) / dt
    script = (m1["ScriptDuration"] - m0["ScriptDuration"]) / dt
    layout = (m1["LayoutDuration"] - m0["LayoutDuration"] + m1["RecalcStyleDuration"] - m0["RecalcStyleDuration"]) / dt
    return {"busy_ms_per_s": round(task * 1000, 1), "script_ms_per_s": round(script * 1000, 1), "layout_ms_per_s": round(layout * 1000, 1),
            "frames_per_s": round(c["raf"] / dt, 1), "draws_per_frame": round(c["draws"] / max(1, c["raf"]), 1), "msgs_per_s": round(c["msgs"] / dt, 1)}


def run(p):
    browser = p.chromium.launch(args=["--autoplay-policy=no-user-gesture-required"])
    ctx = browser.new_context(viewport={"width": 390, "height": 844}, device_scale_factor=3, is_mobile=True, has_touch=True)
    fonts.setup(ctx)
    ctx.add_init_script(INIT)
    page = ctx.new_page()
    page.goto(f"http://127.0.0.1:{PORT}/preview.html#debug")
    page.wait_for_timeout(500)
    page.click("#startBtn")
    page.wait_for_function("() => window.__twoop && window.__twoop.audio.send", timeout=8000)
    page.wait_for_timeout(500)
    cdp = ctx.new_cdp_session(page)
    cdp.send("Performance.enable")
    cdp.send("Emulation.setCPUThrottlingRate", {"rate": THROTTLE})
    out = {}
    out["idle, keyboard"] = measure(page, cdp, 3)

    box = page.locator("#kb").bounding_box()

    def touch(kind, pts):
        cdp.send("Input.dispatchTouchEvent", {"type": kind, "touchPoints": [
            {"x": box["x"] + x, "y": box["y"] + y, "id": i, "radiusX": 4, "radiusY": 4, "force": 1} for (x, y, i) in pts]})

    rows = page.evaluate("() => window.__twoop.layout.rows.map(r => r.keysTop + r.keysH * 0.8)")

    def slide(secs):
        n = int(secs * 60)
        ys = rows[:3]
        touch("touchStart", [(40, y, i + 1) for i, y in enumerate(ys)])
        for k in range(n):
            x = 40 + (box["width"] - 80) * (0.5 - 0.5 * __import__("math").cos(k / n * 6.283))
            touch("touchMove", [(x + 9 * i, y, i + 1) for i, y in enumerate(ys)])
            time.sleep(1 / 60)
        touch("touchEnd", [])

    page.evaluate("() => { Object.assign(window.__twoop.kb, { xPitch: 'round', xRetrig: false }); }")
    out["3 fingers sliding (glide)"] = measure(page, cdp, 3, slide)
    out["release tail after sliding"] = measure(page, cdp, 1.5)
    page.evaluate("() => { Object.assign(window.__twoop.kb, { xPitch: 'step', xRetrig: true }); }")

    def hold(secs):
        touch("touchStart", [(60, rows[0], 1), (120, rows[1], 2)])
        time.sleep(secs)
        touch("touchEnd", [])

    out["2 notes held still"] = measure(page, cdp, 3, hold)
    page.wait_for_timeout(1500)
    page.click("#fab")
    page.wait_for_timeout(500)
    out["idle, panel open"] = measure(page, cdp, 3)
    page.click("#closeBtn")
    page.wait_for_timeout(300)
    page.click("#fabRoll")
    page.wait_for_timeout(600)
    out["idle, roll open"] = measure(page, cdp, 3)
    page.click("#rPlay")
    page.wait_for_timeout(300)
    out["roll playing"] = measure(page, cdp, 4)
    page.click("#rKeys")
    page.wait_for_timeout(600)
    out["roll playing, split with keyboard"] = measure(page, cdp, 4)
    page.click("#rPlay")
    page.wait_for_timeout(800)
    out["idle after stop, split"] = measure(page, cdp, 3)
    browser.close()
    return out


try:
    with sync_playwright() as p:
        res = run(p)
finally:
    server.terminate()
w = max(len(k) for k in res)
print(f"CPU throttle x{THROTTLE}")
print(f"{'scenario':<{w}}  busy ms/s  script ms/s  layout ms/s  frames/s  draws/frame  msgs/s")
for k, v in res.items():
    print(f"{k:<{w}}  {v['busy_ms_per_s']:>9}  {v['script_ms_per_s']:>11}  {v['layout_ms_per_s']:>11}  {v['frames_per_s']:>8}  {v['draws_per_frame']:>11}  {v['msgs_per_s']:>6}")
(ROOT / "test" / "perf_last.json").write_text(json.dumps(res, indent=1))
