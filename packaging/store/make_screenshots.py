"""Store screenshots (1920x1080 PNG) of the DVDBurnie UI.

Drives the static frontend (app/ui, browser mock data) with Playwright. The DVD menu
previews are not mocked: they are rendered by the real menu engine via
`burner menu-preview`, so they look exactly like on the disc. Video thumbnails are
procedural demo frames from make_scenes.py (no third-party imagery).

    python packaging/store/make_scenes.py <scenes>
    python packaging/store/make_screenshots.py <burner.exe> <scenes> <outdir>

Needs: pip install playwright (uses the installed Microsoft Edge).
"""
import base64
import functools
import http.server
import subprocess
import sys
import tempfile
import threading
from pathlib import Path

from playwright.sync_api import sync_playwright

ROOT = Path(__file__).resolve().parents[2]
UI = ROOT / "app" / "ui"
DISC_TITLE = "Summer Holiday 2025"

THUMBS = {
    "Holiday Lake – Day 1.mp4": "day1.jpg",
    "Holiday Lake – Day 2.mp4": "day2.jpg",
    "Beach (phone).mov": "beach.jpg",
    "Wedding 1998 (digitised).avi": "wedding.jpg",
}


def serve(directory):
    class Quiet(http.server.SimpleHTTPRequestHandler):
        def log_message(self, *a):
            pass

    handler = functools.partial(Quiet, directory=str(directory))
    srv = http.server.ThreadingHTTPServer(("127.0.0.1", 0), handler)
    threading.Thread(target=srv.serve_forever, daemon=True).start()
    return srv


def data_url(path, mime):
    return f"data:{mime};base64," + base64.b64encode(Path(path).read_bytes()).decode()


def main(burner, scenes, out):
    burner = str(Path(burner).resolve())
    out = Path(out)
    out.mkdir(parents=True, exist_ok=True)
    scenes = Path(scenes)
    work = Path(tempfile.mkdtemp(prefix="dvdburnie-shots-"))
    cache = {}

    def real_menu(args):
        """Mock replacement for the Tauri `menu_preview` command."""
        names = [
            (n or "").strip() or p.split("\\")[-1].rsplit(".", 1)[0].replace("_", " ")
            for p, n in zip(args["paths"], (args.get("names") or []) + [""] * len(args["paths"]))
        ]
        key = (args["theme"], args["title"], tuple(names), tuple(args.get("durations") or []))
        if key not in cache:
            d = work / f"m{len(cache)}"
            r = subprocess.run(
                [burner, "menu-preview", "--theme", args["theme"], "--title", args["title"], "-o", str(d),
                 "--durations", ",".join(str(x) for x in args.get("durations") or []), *names],
                capture_output=True, text=True, encoding="utf-8", errors="replace",
            )
            if r.returncode:
                print("   menu-preview failed:", r.stderr.strip())
                raise RuntimeError(r.stderr)
            cache[key] = data_url(next(d.glob("menu_*.png")), "image/png")
        return cache[key]

    thumbs = {name: data_url(scenes / f, "image/jpeg") for name, f in THUMBS.items()}
    srv = serve(UI)
    url = f"http://127.0.0.1:{srv.server_address[1]}/index.html"

    with sync_playwright() as pw:
        browser = pw.chromium.launch(channel="msedge")
        ctx = browser.new_context(viewport={"width": 1440, "height": 810}, device_scale_factor=4 / 3)
        page = ctx.new_page()
        page.on("console", lambda m: m.type == "error" and print("   console:", m.text))
        page.expose_function("realMenu", real_menu)

        def patch_app_js(route):
            js = route.fetch().text()
            # Generic drive name; mock job ticks adjustable (window.__tick) for realistic timings.
            js = js.replace("ThinkPad Ultraslim DVD", "DVD RW Drive").replace("ASUS BW-16D1HT", "BD-RE Drive")
            js = js.replace("await sleep(120);", "await sleep(window.__tick || 120);")
            route.fulfill(response=route.fetch(), body=js)

        page.route("**/app.js", patch_app_js)
        page.goto(url)
        page.wait_for_function("typeof MOCK === 'object'")
        page.evaluate(
            """thumbs => {
              MOCK.thumbnail = ({ path }) => { const t = thumbs[path.split('\\\\').pop()]; if (!t) throw 'none'; return t; };
              MOCK.doctor = () => ['ffmpeg', 'ffprobe', 'dvdauthor', 'spumux', 'tsMuxeR']
                .map(name => ({ name, required: true, path: 'tools\\\\' + name + '.exe' }));
              const orig = window.invoke;
              const dur = p => { const t = state.dvd.items.find(x => x.path === p); return t && t.info ? t.info.durationS : 0; };
              window.invoke = (cmd, args = {}) => cmd === 'menu_preview'
                ? window.realMenu({ ...args, durations: args.paths.map(dur) }) : orig(cmd, args);
            }""",
            thumbs,
        )
        page.click("#tools")  # re-run the tool check with the patched doctor
        page.wait_for_timeout(500)

        def shot(name):
            page.wait_for_timeout(700)
            page.screenshot(path=str(out / name))
            print("  ", name)

        def tab(t):
            page.click(f'.tab[data-tab="{t}"]')
            page.wait_for_timeout(300)

        # 1 Video DVD with titles
        tab("dvd")
        page.click("#drop")
        page.wait_for_function("document.querySelectorAll('#tracks > li').length >= 4")
        page.wait_for_timeout(1500)
        page.fill("#title", DISC_TITLE)
        page.select_option("#menu-mode", "on")
        page.wait_for_function("document.querySelector('#menu-img').src.startsWith('data:image/png')", timeout=60000)
        shot("01-video-dvd.png")

        # 2 Menu editor (Neon Highway)
        page.click("#menu-edit")
        page.select_option("#ed-theme", "outrun")
        page.wait_for_timeout(300)
        page.wait_for_function(
            "document.querySelector('#ed-img').src.startsWith('data:image/png') && document.querySelector('#ed-img').complete",
            timeout=60000,
        )
        page.wait_for_timeout(1500)
        shot("02-menu-editor.png")

        # 3 Design gallery
        page.click("#ed-gallery")
        page.wait_for_function(
            "[...document.querySelectorAll('#gallery-grid img')].length >= 11 && "
            "[...document.querySelectorAll('#gallery-grid img')].every(i => i.src.startsWith('data:image/png') && i.complete)",
            timeout=180000,
        )
        shot("03-menu-designs.png")
        page.click("#gallery-close")
        page.click("#ed-close")

        # 4 Burn confirmation + progress
        page.click("#btn-burn")
        page.wait_for_selector("#confirm[open]")
        shot("04-burn-confirm.png")
        # Mock job with realistic timing: 2 min per step under a fake clock, shot during "Burn".
        page.clock.install()
        page.evaluate("window.__tick = 11000")
        page.click("#confirm-yes")
        for _ in range(115):
            page.clock.run_for(11000)
            if page.evaluate("state.job && state.job.steps[state.job.index] === 'Burn' && state.job.fraction >= 0.35"):
                break
        page.wait_for_timeout(300)
        page.screenshot(path=str(out / "05-burn-progress.png"))
        print("   05-burn-progress.png")
        page.evaluate("window.__tick = 120")
        for _ in range(40):
            page.clock.run_for(11000)
            if page.evaluate("!state.job"):
                break
        page.clock.resume()
        page.wait_for_timeout(1000)
        for sel in ("#confirm-yes", "#confirm-no"):
            if page.is_visible(sel):
                page.click(sel)
                break

        # 6 Blu-ray
        tab("bluray")
        page.click("#drop")
        page.wait_for_function("document.querySelectorAll('#tracks > li').length >= 4")
        page.wait_for_timeout(1500)
        page.fill("#title", DISC_TITLE)
        shot("06-bluray.png")

        # 7 Audio CD
        tab("audio")
        page.click("#drop")
        page.wait_for_function("document.querySelectorAll('#tracks > li').length >= 4")
        page.wait_for_timeout(1000)
        page.click("#tracks > li:last-child button.remove")  # 3 s voice memo: too short for a CD
        page.wait_for_timeout(300)
        page.fill("#title", "Synth Summer")
        page.fill("#performer", "Laser Kids")
        shot("07-audio-cd.png")

        # 8 Data disc
        tab("data")
        page.click("#add-folder")
        page.wait_for_timeout(600)
        page.click("#add-files")
        page.wait_for_timeout(600)
        page.fill("#title", "PHOTOS_2025")
        shot("08-data-disc.png")
        browser.close()
    srv.shutdown()


if __name__ == "__main__":
    main(*sys.argv[1:4])
