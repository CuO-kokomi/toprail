"""Check the actual workbench close button in WebKit, without launching desktop services.

Requires Pillow and Playwright with WebKit (python3 -m playwright install webkit).
Run npm --prefix apps/desktop run build, then python3 scripts/check-mac-workbench.py.
"""
from io import BytesIO
from pathlib import Path
from urllib.parse import urlsplit

from PIL import Image
from playwright.sync_api import sync_playwright

DIST = Path(__file__).resolve().parents[1] / "apps/desktop/dist"


def serve_dist(route):
    # Use only local build assets; no dev server, network or Tauri setup.
    name = urlsplit(route.request.url).path.lstrip("/") or "index.html"
    asset = (DIST / name).resolve()
    if DIST in asset.parents and asset.is_file():
        route.fulfill(path=asset)
    else:
        route.abort()


def check(page, scale):
    page.route("**/*", serve_dist)
    page.add_init_script("Object.defineProperty(navigator, 'platform', {value: 'MacIntel'})")
    page.goto("http://toprail.test/#/overlay/doctor")
    button = page.locator(".tr-mac-close")
    button.wait_for()
    # Match MacOsWindowController::overlay_mask, including below the rail breakpoint.
    radius = page.locator(".toprail-overlay-shell").evaluate("e => getComputedStyle(e).borderRadius")
    assert radius == "24px", radius
    box = button.bounding_box()
    assert box["width"] >= 26 and box["height"] >= 28, box
    clip = dict(x=box["x"] - 6, y=box["y"] - 6,
                width=box["width"] + 12, height=box["height"] + 12)

    def capture():
        return Image.open(BytesIO(page.screenshot(clip=clip, animations="disabled")))

    page.mouse.move(0, 0)
    idle = capture()

    def compare(label, changed=True):
        # Allow antialiasing around the 13px dot, but never a halo on the hit area.
        shot = capture()
        assert shot.size == idle.size
        inside = outside = 0
        for y in range(shot.height):
            for x in range(shot.width):
                a, b = idle.getpixel((x, y)), shot.getpixel((x, y))
                if max(abs(i - j) for i, j in zip(a, b)) <= 5:
                    continue
                dx, dy = x + 0.5 - shot.width / 2, y + 0.5 - shot.height / 2
                if dx * dx + dy * dy <= (8 * scale) ** 2:
                    inside += 1
                else:
                    outside += 1
        assert not outside, f"{label}: {outside} pixels changed outside the dot"
        assert bool(inside) == changed, f"{label}: unexpected glyph visibility"

    button.hover()
    compare("hover")
    page.mouse.move(0, 0)
    compare("leave", False)
    button.focus()
    # A keyboard action enables :focus-visible even on systems where Tab skips buttons.
    page.keyboard.press("ArrowRight")
    assert button.evaluate("e => e.matches(':focus-visible')")
    button.hover()
    assert button.evaluate("e => e.matches(':focus-visible:hover')")
    compare("hover with keyboard focus")
    page.mouse.move(0, 0)
    compare("keyboard focus")
    button.click()
    page.wait_for_url("**/#/hud")
    button.wait_for(state="detached")


if __name__ == "__main__":
    if not (DIST / "index.html").exists():
        raise SystemExit("Build the desktop frontend first.")
    with sync_playwright() as playwright:
        browser = playwright.webkit.launch()
        for scale in (1, 2):
            for width, height in ((820, 528), (600, 380)):
                page = browser.new_page(
                    viewport=dict(width=width, height=height), device_scale_factor=scale
                )
                page.set_default_timeout(5000)
                check(page, scale)
                page.close()
                print(f"WebKit workbench OK: {width}x{height} @ {scale}x")
        browser.close()
