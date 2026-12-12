"""Plot native measurements without external packages, fonts, or network requests."""
from html import escape
import json
from math import ceil
from pathlib import Path
import sys


def chart(data):
    rows = data["seek_by_spacing"]
    plotted = [r for r in rows if r["memory"]["checkpoint_count"] > 1]
    initial = next(r for r in rows if r["memory"]["checkpoint_count"] == 1)
    seek_max = 10 * ceil(max(r["seek"]["p50_ns"] for r in plotted) / 10_000)
    mib_max = ceil(max(r["memory"]["checkpoints_bytes"] for r in plotted) / 2**20)
    height = 284 + len(plotted) * 48
    ink, soft, cyan, amber = "#f4eee1", "#b5bdc2", "#6ae2ee", "#ffc073"
    items = [
        f'<svg xmlns="http://www.w3.org/2000/svg" width="1080" height="{height}" viewBox="0 0 1080 {height}" role="img" aria-labelledby="title desc">',
        '<title id="title">The checkpoint tradeoff</title>',
        '<desc id="desc">Shorter checkpoint intervals increase retained memory and reduce median random seek time on the Eclipse guest. The highlighted row shows the default.</desc>',
        '<style>text{font-family:ui-sans-serif,system-ui,sans-serif}.num{font-family:ui-monospace,Menlo,Consolas,monospace}</style>',
    ]

    def rect(x, y, w, h, fill, radius=0, stroke="none"):
        items.append(f'<rect x="{x}" y="{y}" width="{w:g}" height="{h}" rx="{radius}" fill="{fill}" stroke="{stroke}" stroke-width="2"/>')

    def text(x, y, label, size=16, color=ink, align="start", bold=500, mono=False):
        css = ' class="num"' if mono else ""
        items.append(f'<text x="{x}" y="{y}" font-size="{size}" font-weight="{bold}" fill="{color}" text-anchor="{align}"{css}>{escape(label)}</text>')

    rect(0, 0, 1080, height, "#11161a", 14)
    rect(43, 34, 30, 24, "none", 3, cyan)
    rect(52, 43, 30, 24, "#11161a", 3, amber)
    text(105, 61, "The checkpoint tradeoff", 32, bold=650)
    text(44, 104, f'Eclipse   /   {data["instructions"]:,} instructions   /   {initial["seek"]["n"]} seeks per interval   /   {data["host"]}', 18, soft)
    text(44, 158, "Interval", 18, bold=600)
    text(225, 158, "Median seek", 18, cyan, bold=600)
    text(650, 158, "Checkpoint memory", 18, amber, bold=600)
    text(44, 183, "events", 15, soft)
    for x, limit in [(225, f"{seek_max} µs"), (650, f"{mib_max} MiB")]:
        text(x, 183, "0", 14, soft, mono=True)
        text(x+273, 183, limit, 14, soft, "end", mono=True)
    for i, row in enumerate(plotted):
        y = 214 + i * 48
        selected = row["spacing"] == data["default_spacing"]
        if selected:
            rect(25, y-19, 1030, 41, "#223138", 5)
            rect(25, y-19, 4, 41, ink, 2)
            text(120, y+5, "DEFAULT", 12, ink, bold=750, mono=True)
        text(44, y+7, f'{row["spacing"]:,}', 17, ink, mono=True)
        t = row["seek"]["p50_ns"]/1000
        m = row["memory"]["checkpoints_bytes"]/2**20
        for x, width, color in [(225, t/seek_max, cyan), (650, m/mib_max, amber)]:
            rect(x, y-6, 273, 15, "#2b363c", 2)
            rect(x, y-6, 273*width, 15, color, 2)
        text(601, y+7, f"{t:.2f} µs", 16, cyan, "end", mono=True)
        text(1036, y+7, f"{m:.3f} MiB", 16, amber, "end", mono=True)
    rect(44, height-69, 992, 1, "#36424a")
    text(44, height-30, "Initial checkpoint only", 17, soft)
    text(601, height-30, f'{initial["seek"]["p50_ns"]/1000:.2f} µs', 16, cyan, "end", mono=True)
    text(1036, height-30, f'{initial["memory"]["checkpoints_bytes"]/2**20:.3f} MiB', 16, amber, "end", mono=True)
    return "\n".join(items + ["</svg>", ""])


if __name__ == "__main__":
    folder = Path(sys.argv[1]) if len(sys.argv) > 1 else Path(__file__).resolve().parent
    measurements = json.loads((folder / "native.json").read_text())
    (folder / "seek.svg").write_text(chart(measurements))
