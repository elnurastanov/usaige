#!/usr/bin/env python3
"""Draws the Usaige app icon: a progress bar bent into a "U", 90 % full, with a gap between bar and track.

Writes the Icon Composer layers (apps/macos/Usaige/AppIcon.icon/Assets/) and a flat preview (design/usaige-icon.svg).
Run from anywhere: python3 apps/macos/scripts/make-icon.py
"""
import math
import pathlib

ROOT = pathlib.Path(__file__).resolve().parents[3]
ICON = ROOT / "apps/macos/Usaige/AppIcon.icon/Assets"

# Designed on Apple's 1024 grid (824 tile, 100 margin), then scaled to the full-bleed 1024 canvas the system masks.
S, O = 1024 / 824, 100
X = lambda v: (v - O) * S
X1, X2 = X(352), X(672)          # arm centrelines
Y_TOP, Y_ARC = X(300), X(600)    # top of the arms, centre of the bottom arc
R = 160 * S                      # bottom arc radius
TRACK = 150 * S                  # track width
GAP = 16 * S                     # 2 px at a 128 px icon
BAR = TRACK - 2 * GAP            # progress width
PROGRESS = 0.90

ARM = Y_ARC - Y_TOP
LENGTH = 2 * ARM + math.pi * R


def u_outline(fraction, width):
    """Filled outline of a round-capped stroke along the U, from the top of the left arm, `fraction` of the way."""
    h = width / 2
    y_end = Y_ARC - (fraction * LENGTH - ARM - math.pi * R)
    f = lambda v: f"{v:.2f}"
    return (
        f"M{f(X1 - h)} {f(Y_TOP)} V{f(Y_ARC)} A{f(R + h)} {f(R + h)} 0 0 0 {f(X2 + h)} {f(Y_ARC)} V{f(y_end)} "
        f"A{f(h)} {f(h)} 0 0 0 {f(X2 - h)} {f(y_end)} V{f(Y_ARC)} A{f(R - h)} {f(R - h)} 0 0 1 {f(X1 + h)} {f(Y_ARC)} "
        f"V{f(Y_TOP)} A{f(h)} {f(h)} 0 0 0 {f(X1 - h)} {f(Y_TOP)} Z"
    )


def svg(body):
    return f'<svg xmlns="http://www.w3.org/2000/svg" width="1024" height="1024" viewBox="0 0 1024 1024">{body}</svg>\n'


track = f'<path d="{u_outline(1.0, TRACK)}" fill="#FFFFFF" fill-opacity="0.28"/>'
bar = f'<path d="{u_outline(PROGRESS, BAR)}" fill="#FFFFFF"/>'
tile = ('<defs><linearGradient id="bg" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="#21A9B5"/>'
        '<stop offset="1" stop-color="#1B97A2"/></linearGradient></defs>'
        '<rect width="1024" height="1024" rx="229" fill="url(#bg)"/>')

ICON.mkdir(parents=True, exist_ok=True)
(ICON / "track.svg").write_text(svg(track))
(ICON / "progress.svg").write_text(svg(bar))
(ROOT / "design").mkdir(exist_ok=True)
(ROOT / "design/usaige-icon.svg").write_text(svg(tile + track + bar))
print("Icon layers written to", ICON)
