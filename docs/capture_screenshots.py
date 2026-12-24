"""Captures real high-DPI screenshots of the Quinti Desktop Studio UI.

    python docs/capture_screenshots.py

Uses the compiled `apps/desktop/dist/` frontend and real pure-Rust `hayro` PDF renders
produced by `release/quinti-cli.exe` (zero mocked UI — 100% real Quinti React + CSS).

Outputs (in docs/images/):
  - quinti-home.png
  - quinti-studio.png
  - quinti-organize.png
  - quinti-alltools-light.png

Requires: playwright (`pip install playwright`) + Chrome or Edge installed.
"""

import base64
import functools
import http.server
import json
import os
import shutil
import socketserver
import subprocess
import sys
import tempfile
import threading
import time
from playwright.sync_api import sync_playwright

ROOT = os.path.normpath(os.path.join(os.path.dirname(os.path.abspath(__file__)), ".."))
DIST_DIR = os.path.join(ROOT, "apps", "desktop", "dist")
OUT_DIR = os.path.join(ROOT, "docs", "images")
CLI_CANDIDATES = [
    os.path.join(ROOT, "release", "quinti-cli.exe"),
    os.path.join(ROOT, "target", "release", "quinti.exe"),
    os.path.join(ROOT, "target", "release", "quinti"),
]


def find_cli():
    for p in CLI_CANDIDATES:
        if os.path.exists(p):
            return p
    raise FileNotFoundError("Could not find quinti CLI binary. Build with cargo build --release -p quinti-cli.")


def find_browser():
    for p in (
        r"C:\Program Files\Google\Chrome\Application\chrome.exe",
        r"C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe",
        r"C:\Program Files\Microsoft\Edge\Application\msedge.exe",
    ):
        if os.path.exists(p):
            return p
    return None


def start_static_server(directory):
    handler = functools.partial(http.server.SimpleHTTPRequestHandler, directory=directory)

    class QuietHandler(http.server.SimpleHTTPRequestHandler):
        def __init__(self, *args, **kwargs):
            super().__init__(*args, directory=directory, **kwargs)

        def log_message(self, format, *args):
            pass

    httpd = socketserver.TCPServer(("127.0.0.1", 0), QuietHandler)
    port = httpd.server_address[1]
    t = threading.Thread(target=httpd.serve_forever, daemon=True)
    t.start()
    return httpd, port


def generate_real_pdf_payload(cli_bin, tmp_dir):
    sample_pdf = os.path.join(tmp_dir, "Q4_Architecture_Review.pdf")
    pages_dir = os.path.join(tmp_dir, "rendered")
    os.makedirs(pages_dir, exist_ok=True)

    subprocess.run([cli_bin, "sample", "-o", sample_pdf, "--pages", "6"], check=True, capture_output=True)
    subprocess.run(
        [cli_bin, "to-images", sample_pdf, "-o", pages_dir, "--format", "png", "--dpi", "150"],
        check=True,
        capture_output=True,
    )

    meta = json.loads(subprocess.check_output([cli_bin, "inspect", sample_pdf, "--json"], text=True))
    preflight = json.loads(subprocess.check_output([cli_bin, "preflight", sample_pdf, "--json"], text=True))
    summary = json.loads(subprocess.check_output([cli_bin, "summary", sample_pdf, "--json"], text=True))

    # Override display filename cleanly for showcase
    meta["file_name"] = "Q4_Architecture_Review.pdf"
    meta["file_path"] = "/Documents/Q4_Architecture_Review.pdf"

    pages_b64 = {}
    from PIL import Image

    import re
    for fname in sorted(os.listdir(pages_dir)):
        if fname.endswith(".png"):
            fpath = os.path.join(pages_dir, fname)
            m = re.search(r"(\d+)\.png$", fname)
            if not m:
                continue
            pnum = int(m.group(1))
            with Image.open(fpath) as im:
                w, h = im.size
            with open(fpath, "rb") as f:
                b64 = base64.b64encode(f.read()).decode("ascii")
            pages_b64[str(pnum)] = {
                "page_number": pnum,
                "width": w,
                "height": h,
                "data_url": f"data:image/png;base64,{b64}",
            }

    return {
        "meta": meta,
        "preflight": preflight,
        "summary": summary,
        "pages": pages_b64,
    }


def build_tauri_shim(payload):
    payload_json = json.dumps(payload)
    return f"""
(() => {{
  const DATA = {payload_json};
  const recentFiles = [
    {{
      path: DATA.meta.file_path,
      name: "Q4_Architecture_Review.pdf",
      pages: DATA.meta.page_count,
      sizeBytes: DATA.meta.file_size_bytes,
      openedAt: "Just now",
      starred: true
    }},
    {{
      path: "/Documents/Vendor_MSA_2026_Signed.pdf",
      name: "Vendor_MSA_2026_Signed.pdf",
      pages: 14,
      sizeBytes: 428190,
      openedAt: "09:42",
      starred: true
    }},
    {{
      path: "/Documents/Invoice_INV-2026-084.pdf",
      name: "Invoice_INV-2026-084.pdf",
      pages: 2,
      sizeBytes: 64210,
      openedAt: "Yesterday",
      starred: false
    }},
    {{
      path: "/Documents/Product_Roadmap_v2.pdf",
      name: "Product_Roadmap_v2.pdf",
      pages: 18,
      sizeBytes: 1842000,
      openedAt: "Mon",
      starred: false
    }}
  ];
  try {{
    if (!localStorage.getItem("quinti.recent.v1")) {{
      localStorage.setItem("quinti.recent.v1", JSON.stringify(recentFiles));
    }}
  }} catch (_) {{}}

  let cbSeq = 1;
  const callbacks = new Map();
  window.__TAURI_INTERNALS__ = {{
    metadata: {{
      currentWindow: {{ label: "main" }},
      currentWebview: {{ label: "main", windowLabel: "main" }}
    }},
    transformCallback(cb, once) {{
      const id = cbSeq++;
      callbacks.set(id, {{ cb, once }});
      return id;
    }},
    unregisterCallback(id) {{
      callbacks.delete(id);
    }},
    convertFileSrc(p) {{ return p; }},
    async invoke(cmd, args = {{}}) {{
      if (cmd === "cmd_get_startup_files") return [];
      if (cmd === "cmd_inspect_pdf") return DATA.meta;
      if (cmd === "cmd_render_page") {{
        const p = String(args.page || 1);
        return DATA.pages[p] || DATA.pages["1"];
      }}
      if (cmd === "cmd_preflight_audit") return DATA.preflight;
      if (cmd === "cmd_summarize_pdf") return DATA.summary;
      if (cmd === "cmd_list_bookmarks") return [
        {{ title: "1. Executive Summary", page_number: 1, depth: 0 }},
        {{ title: "2. Pure-Rust Engine Benchmarks", page_number: 2, depth: 0 }},
        {{ title: "3. Security & Sandboxing", page_number: 4, depth: 0 }},
        {{ title: "4. Deployment Checklist", page_number: 6, depth: 0 }}
      ];
      if (cmd === "cmd_list_form_fields") return [];
      if (cmd === "cmd_inspect_page_elements") return {{
        page_number: args.page || 1,
        width_pt: 595,
        height_pt: 842,
        text_blocks: [],
        image_blocks: []
      }};
      if (cmd === "cmd_search_text") return [];
      if (cmd.startsWith("plugin:event|")) return 1;
      if (cmd.startsWith("plugin:window|")) return false;
      return null;
    }}
  }};
  window.__TAURI_EVENT_PLUGIN_INTERNALS__ = {{
    unregisterListener() {{}}
  }};
}})();
"""


def main():
    os.makedirs(OUT_DIR, exist_ok=True)
    cli_bin = find_cli()
    browser_exe = find_browser()
    tmp_dir = tempfile.mkdtemp(prefix="quinti-shots-")

    try:
        payload = generate_real_pdf_payload(cli_bin, tmp_dir)
        shim = build_tauri_shim(payload)
        httpd, port = start_static_server(DIST_DIR)
        url = f"http://127.0.0.1:{port}/"

        with sync_playwright() as p:
            launch_kwargs = {"headless": True}
            if browser_exe:
                launch_kwargs["executable_path"] = browser_exe
            browser = p.chromium.launch(**launch_kwargs)
            context = browser.new_context(
                viewport={"width": 1440, "height": 900},
                device_scale_factor=1.5,
            )
            context.add_init_script(shim)
            page = context.new_page()
            page.on("pageerror", lambda err: print("PAGEERROR:", err, file=sys.stderr))
            page.goto(url, wait_until="networkidle")
            page.wait_for_timeout(700)

            # 1. Home Dashboard (Dark Studio)
            home_out = os.path.join(OUT_DIR, "quinti-home.png")
            page.screenshot(path=home_out)
            print("Saved", home_out, file=sys.stderr)

            # 2. Open Q4_Architecture_Review.pdf -> Document Studio (with Print Preflight open)
            page.get_by_text("Q4_Architecture_Review.pdf").first.click()
            page.wait_for_selector(".studio-body img", timeout=8000)
            page.wait_for_timeout(800)
            # Click the Preflight Audit icon on the right rail (or fall back to Quick Summary)
            pf_btn = page.locator("button[title*='Preflight'], button[aria-label*='Preflight']").first
            if pf_btn.count() > 0:
                pf_btn.click()
                page.wait_for_timeout(500)
            studio_out = os.path.join(OUT_DIR, "quinti-studio.png")
            page.screenshot(path=studio_out)
            print("Saved", studio_out, file=sys.stderr)

            # 3. Organize Pages Grid
            org_btn = page.get_by_text("Organize Pages Grid", exact=False).first
            org_btn.click()
            page.wait_for_timeout(900)
            cards = page.locator(".org-grid-card, .org-card, .organize-card")
            if cards.count() >= 2:
                cards.nth(0).click()
                cards.nth(2).click()
                page.wait_for_timeout(300)
            org_out = os.path.join(OUT_DIR, "quinti-organize.png")
            page.screenshot(path=org_out)
            print("Saved", org_out, file=sys.stderr)

            # Close Organize Grid overlay (Escape)
            page.keyboard.press("Escape")
            page.wait_for_timeout(300)

            # 4. Light Paper Theme + 34-Tool All Tools Directory
            theme_btn = page.locator("button[title*='Light'], button[title*='light'], button[title*='theme']").first
            if theme_btn.count() > 0:
                theme_btn.click()
            else:
                page.evaluate("document.documentElement.dataset.theme = 'light'")
            page.wait_for_timeout(250)
            page.locator("button:has-text('All tools')").first.click()
            page.wait_for_timeout(600)
            light_out = os.path.join(OUT_DIR, "quinti-alltools-light.png")
            page.screenshot(path=light_out)
            print("Saved", light_out, file=sys.stderr)

            browser.close()
        httpd.shutdown()
    finally:
        shutil.rmtree(tmp_dir, ignore_errors=True)


if __name__ == "__main__":
    main()
