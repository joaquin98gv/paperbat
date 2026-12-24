"""Generates Quinti's README & GitHub brand graphics from real docs/bench.ps1 measurements.

    python docs/speed_chart.py

Outputs (next to this script):
  - docs/wordmark.png        (dark-theme README header)
  - docs/wordmark-light.png  (light-theme README header)
  - docs/speed.gif           (animated benchmark chart from docs/bench.ps1)
  - docs/social.png          (1280x640 GitHub Social Preview card)

Requires Pillow (`pip install pillow`).
"""

import os
import sys
from PIL import Image, ImageDraw, ImageFont

DIR = os.path.dirname(os.path.abspath(__file__))
ICON_PATH = os.path.normpath(
    os.path.join(DIR, "..", "apps", "desktop", "src-tauri", "icons", "icon.png")
)

# Palette aligned with GitHub dark canvas + Quinti coral-crimson accent
BG_DARK = (13, 17, 23)
CARD_DARK = (22, 27, 34)
BORDER_DARK = (48, 54, 61)
FG_DARK = (240, 243, 246)
MUTED_DARK = (139, 148, 158)
ACCENT = (229, 72, 77)       # Quinti crimson
ACCENT_SOFT = (244, 108, 86) # Coral glow
RUST_BAR = (224, 90, 58)
TEAL_BAR = (56, 189, 248)
EMERALD = (52, 211, 153)

FG_LIGHT = (15, 23, 42)
MUTED_LIGHT = (71, 85, 105)

# Real median timings (ms) measured via docs/bench.ps1 (Windows 11 x64 --release,
# full CLI process spawn + disk I/O, median of 3 runs after 1 warm-up).
ROWS = [
    ("Offline extractive summary (10 pages)", 14.6, ACCENT_SOFT),
    ("Export 10-page PDF -> Markdown (.md)", 15.9, RUST_BAR),
    ("Inspect 10-page PDF metadata (JSON)", 16.5, RUST_BAR),
    ("Print & font preflight audit (10 pages)", 16.5, RUST_BAR),
    ("Export 10-page PDF -> Word (.docx)", 17.3, RUST_BAR),
    ("Compress 10-page PDF (balanced)", 18.4, RUST_BAR),
    ("Encrypt 10-page PDF (AES-256)", 20.6, RUST_BAR),
    ("Merge 15 pages (10 + 5 PDFs)", 22.1, RUST_BAR),
    ("Render page 1 to 150 DPI PNG (hayro)", 34.6, TEAL_BAR),
]

FOOT = [
    "Measured end-to-end (process launch + PDF parse + write) via docs/bench.ps1 on Windows 11 x64 (--release).",
    "Median of 3 runs on a 10-page PDF. Binary footprints: 5.91 MB NSIS installer, 8.45 MB MSI, 12.46 MB CLI+MCP.",
]


def load_font(candidates, size):
    search_dirs = (
        "C:/Windows/Fonts",
        "/usr/share/fonts/truetype/dejavu",
        "/System/Library/Fonts/Supplemental",
    )
    for name in candidates:
        for base in search_dirs:
            path = os.path.join(base, name)
            if os.path.exists(path):
                return ImageFont.truetype(path, size)
    return ImageFont.load_default()


def font_bold(size):
    return load_font(("segoeuib.ttf", "DejaVuSans-Bold.ttf", "arialbd.ttf"), size)


def font_semi(size):
    return load_font(("seguisb.ttf", "segoeuib.ttf", "DejaVuSans-Bold.ttf"), size)


def font_reg(size):
    return load_font(("segoeui.ttf", "DejaVuSans.ttf", "arial.ttf"), size)


def load_icon(size, radius=None):
    im = Image.open(ICON_PATH).convert("RGBA")
    im = im.resize((size, size), Image.Resampling.LANCZOS)
    if radius:
        mask = Image.new("L", (size, size), 0)
        md = ImageDraw.Draw(mask)
        md.rounded_rectangle((0, 0, size, size), radius=radius, fill=255)
        out = Image.new("RGBA", (size, size), (0, 0, 0, 0))
        out.paste(im, (0, 0), mask)
        return out
    return im


def ease_out_cubic(t):
    return 1.0 - (1.0 - t) ** 3


def build_wordmark(path, dark=True):
    w, h = 920, 210
    img = Image.new("RGBA", (w, h), (0, 0, 0, 0))
    d = ImageDraw.Draw(img)

    icon_size = 132
    icon = load_icon(icon_size, radius=28)

    title_font = font_bold(90)
    sub_font = font_semi(20)
    title_text = "Quinti"
    sub_text = "PURE-RUST OFFLINE PDF STUDIO  ·  CLI  ·  22-TOOL MCP"

    title_w = d.textlength(title_text, font=title_font)
    sub_w = d.textlength(sub_text, font=sub_font)
    text_block_w = max(title_w, sub_w)

    gap = 32
    total_w = icon_size + gap + text_block_w
    start_x = int((w - total_w) / 2)
    icon_y = int((h - icon_size) / 2)

    img.alpha_composite(icon, (start_x, icon_y))

    fg = FG_DARK if dark else FG_LIGHT
    muted = MUTED_DARK if dark else MUTED_LIGHT

    tx = start_x + icon_size + gap
    d.text((tx, 20), title_text, font=title_font, fill=fg)
    # Small crimson accent dot right after the wordmark
    dot_x = int(tx + title_w + 10)
    d.ellipse((dot_x, 88, dot_x + 14, 102), fill=ACCENT)
    d.text((tx + 2, 148), sub_text, font=sub_font, fill=muted)

    img.save(path, optimize=True)
    print(f"wrote {path} ({os.path.getsize(path) // 1024} KiB)", file=sys.stderr)


def build_speed_gif(path):
    w, h = 880, 660
    title_f = font_bold(28)
    sub_f = font_reg(16)
    label_f = font_semi(16)
    val_f = font_bold(15)
    badge_f = font_semi(13)
    small_f = font_reg(13)

    bar_x = 345
    bar_max = 460
    max_ms = 45.0
    row0 = 128
    pitch = 49

    def render_frame(progress):
        img = Image.new("RGB", (w, h), BG_DARK)
        d = ImageDraw.Draw(img)

        # Header
        d.text((36, 26), "End-to-end pure-Rust PDF latency", font=title_f, fill=FG_DARK)
        d.text(
            (36, 64),
            "Full process launch + parse + write on a 10-page PDF. Shorter is faster.",
            font=sub_f,
            fill=MUTED_DARK,
        )

        # Top-right badge pill
        pill = "100% Offline  ·  #![forbid(unsafe_code)]"
        pw = int(d.textlength(pill, font=badge_f)) + 24
        px = w - 36 - pw
        d.rounded_rectangle((px, 32, px + pw, 60), 14, fill=CARD_DARK, outline=BORDER_DARK)
        d.text((px + 12, 38), pill, font=badge_f, fill=EMERALD)

        # Subtle vertical scale grid lines (0, 10, 20, 30, 40 ms)
        grid_top = row0 - 16
        grid_bot = row0 + len(ROWS) * pitch - 10
        for tick in (0, 10, 20, 30, 40):
            gx = bar_x + int(bar_max * (tick / max_ms))
            d.line((gx, grid_top, gx, grid_bot), fill=(30, 36, 45), width=1)
            tick_lbl = f"{tick} ms"
            tw = d.textlength(tick_lbl, font=small_f)
            d.text((gx - tw / 2, grid_top - 18), tick_lbl, font=small_f, fill=MUTED_DARK)

        # Rows
        for idx, (label, ms, color) in enumerate(ROWS):
            y = row0 + idx * pitch
            d.text((36, y + 6), label, font=label_f, fill=FG_DARK)

            # Background track
            d.rounded_rectangle(
                (bar_x, y + 7, bar_x + bar_max, y + 29), 5, fill=CARD_DARK
            )

            t = ease_out_cubic(min(1.0, max(0.0, progress * 1.35 - idx * 0.05)))
            bw = max(4, int(round(bar_max * (ms / max_ms) * t)))
            d.rounded_rectangle((bar_x, y + 7, bar_x + bw, y + 29), 5, fill=color)

            if t > 0.72:
                d.text((bar_x + bw + 12, y + 8), f"{ms:.1f} ms", font=val_f, fill=FG_DARK)

        # Footer divider + notes
        d.line((36, h - 72, w - 36, h - 72), fill=BORDER_DARK, width=1)
        for i, line in enumerate(FOOT):
            d.text((36, h - 56 + i * 20), line, font=small_f, fill=MUTED_DARK)

        return img

    steps = 30
    frames = [render_frame(k / steps) for k in range(steps + 1)]
    frames.append(frames[-1])
    pal = [
        f.quantize(colors=64, method=Image.Quantize.MEDIANCUT, dither=Image.Dither.NONE)
        for f in frames
    ]
    durations = [35] * (len(pal) - 1) + [4500]
    pal[0].save(
        path,
        save_all=True,
        append_images=pal[1:],
        duration=durations,
        loop=0,
        optimize=True,
        disposal=1,
    )
    print(f"wrote {path} ({os.path.getsize(path) // 1024} KiB, {len(pal)} frames)", file=sys.stderr)


def build_social_card(path):
    w, h = 1280, 640
    img = Image.new("RGBA", (w, h), BG_DARK + (255,))
    d = ImageDraw.Draw(img)

    # Subtle top crimson accent bar
    d.rectangle((0, 0, w, 8), fill=ACCENT)

    # Inner dark studio frame
    d.rounded_rectangle((48, 48, w - 48, h - 48), 24, fill=CARD_DARK, outline=BORDER_DARK, width=2)

    # Logo + title row
    icon = load_icon(142, radius=30)
    img.alpha_composite(icon, (96, 108))

    title_f = font_bold(82)
    tag_f = font_reg(29)
    pill_val_f = font_bold(32)
    pill_lbl_f = font_reg(18)
    foot_f = font_semi(20)

    d.text((266, 98), "Quinti", font=title_f, fill=FG_DARK)
    d.text(
        (268, 214),
        "Free, 100% offline Adobe Acrobat alternative in pure Rust.",
        font=tag_f,
        fill=MUTED_DARK,
    )

    # 4 metric cards
    stats = [
        ("5.91 MB", "Windows NSIS Installer", ACCENT_SOFT),
        ("15–35 ms", "Pure-Rust Operations", TEAL_BAR),
        ("34 Tools", "Desktop PDF Studio", EMERALD),
        ("22 Tools", "Built-in MCP Server", (192, 132, 252)),
    ]
    card_w = 248
    card_h = 132
    gap = 24
    start_x = 96
    card_y = 320
    for i, (val, lbl, col) in enumerate(stats):
        cx = start_x + i * (card_w + gap)
        d.rounded_rectangle(
            (cx, card_y, cx + card_w, card_y + card_h),
            16,
            fill=BG_DARK,
            outline=BORDER_DARK,
            width=2,
        )
        d.rounded_rectangle((cx + 22, card_y + 22, cx + 62, card_y + 28), 3, fill=col)
        d.text((cx + 22, card_y + 40), val, font=pill_val_f, fill=FG_DARK)
        d.text((cx + 22, card_y + 88), lbl, font=pill_lbl_f, fill=MUTED_DARK)

    # Footer bar
    d.text(
        (96, 514),
        "#![forbid(unsafe_code)]  ·  hayro + lopdf + Tauri 2  ·  Zero Cloud  ·  MIT License",
        font=foot_f,
        fill=MUTED_DARK,
    )
    d.text(
        (w - 96 - d.textlength("github.com/TargetZero1/paperbat", font=foot_f), 514),
        "github.com/TargetZero1/paperbat",
        font=foot_f,
        fill=ACCENT_SOFT,
    )

    img.convert("RGB").save(path, optimize=True)
    print(f"wrote {path} ({os.path.getsize(path) // 1024} KiB)", file=sys.stderr)


def main():
    build_wordmark(os.path.join(DIR, "wordmark.png"), dark=True)
    build_wordmark(os.path.join(DIR, "wordmark-light.png"), dark=False)
    build_speed_gif(os.path.join(DIR, "speed.gif"))
    build_social_card(os.path.join(DIR, "social.png"))


if __name__ == "__main__":
    main()
