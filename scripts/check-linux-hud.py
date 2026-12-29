"""Smoke test a Linux Toprail binary inside a dedicated 1280x800 Xvfb display."""
import os
import re
import subprocess
import sys
import tempfile
import time
from functools import partial
from http.server import SimpleHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from threading import Thread

from PIL import ImageGrab


def query_x11(*args):
    # WebKit startup windows can disappear between XQueryTree and the
    # geometry/property lookup. Discard that snapshot, not the whole test.
    try:
        return subprocess.check_output(args, text=True, stderr=subprocess.PIPE)
    except subprocess.CalledProcessError as exc:
        if "Bad Window" in exc.stderr or "Bad Drawable" in exc.stderr:
            print(f"Transient X11 window change during {args[0]}; retrying", flush=True)
            return ""
        print(exc.stderr, file=sys.stderr)
        raise


def check(app):
    deadline = time.monotonic() + 40
    last = "no Toprail window"
    while time.monotonic() < deadline:
        if app.poll() is not None:
            raise SystemExit(f"App exited with code {app.returncode}")
        tree = query_x11("xwininfo", "-root", "-tree")
        for line in tree.splitlines():
            if '"Toprail"' not in line:
                continue
            match = re.search(r'(0x[0-9a-f]+).*?\s(\d+)x(\d+)([+-]\d+)([+-]\d+)', line)
            if not match:
                continue
            xid, *geometry = match.groups()
            w, h, x, y = map(int, geometry)
            props = query_x11("xprop", "-id", xid, "_NET_WM_WINDOW_TYPE")
            last = f"{line.strip()} {props.strip()}"
            if "_DOCK" not in props or abs(x + w / 2 - 640) > 2 or not 0 <= y <= 40:
                continue
            # A tray icon, a mapped but empty transparent window or a blank
            # WebView must not be enough to pass the visibility check.
            image = ImageGrab.grab(xdisplay=os.environ["DISPLAY"]).convert("RGB")
            crop = image.crop((600, y, 680, y + min(48, h)))
            colors = crop.getcolors(4096) or []
            last += f" top-centre colors={len(colors)}"
            if len(colors) >= 10 and any(max(rgb) > 80 for _, rgb in colors):
                print(f"Visible top-centre HUD: {last}", flush=True)
                return
        time.sleep(0.5)
    raise SystemExit(f"HUD was not visibly rendered: {last}")


def main():
    if os.environ.get("GITHUB_ACTIONS") != "true":
        raise SystemExit("Run only in the isolated CI display.")
    with tempfile.TemporaryDirectory() as home:
        env = dict(os.environ, HOME=home, XDG_CONFIG_HOME=home + "/config",
                   XDG_DATA_HOME=home + "/data", XDG_CACHE_HOME=home + "/cache",
                   XDG_CURRENT_DESKTOP="ubuntu:GNOME", XDG_SESSION_TYPE="wayland",
                   GDK_SCALE="1", RUST_LOG="toprail=info")
        # WebKit helpers can still write Mesa's disk cache while the temporary
        # home is being removed. Keep rendering enabled; skip disk caching only.
        env["MESA_SHADER_CACHE_DISABLE"] = "true"
        # Emulate the XWayland path. No native Wayland compositor is claimed here.
        env.pop("GDK_BACKEND", None)
        env.pop("WAYLAND_DISPLAY", None)
        if "--dev" in sys.argv:
            handler = partial(SimpleHTTPRequestHandler, directory="apps/desktop/dist")
            server = ThreadingHTTPServer(("127.0.0.1", 1420), handler)
            Thread(target=server.serve_forever, daemon=True).start()
        app = subprocess.Popen([str(Path(sys.argv[1]).resolve())], env=env)
        try:
            check(app)
        finally:
            app.terminate()
            try:
                app.wait(timeout=5)
            except subprocess.TimeoutExpired:
                app.kill()
                app.wait()


if __name__ == "__main__":
    main()
