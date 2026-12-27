#!/usr/bin/env python3
"""Generates the per-theme PWA icons: static/icons/<theme>[-maskable].svg and static/manifests/<theme>.json.
PNGs are rendered from the SVGs with any renderer (see README of the commit); run: python3 scripts/make_icons.py"""
import json, os
PULSE = "M68 265 H175 L215 152 L278 382 L318 234 L340 262 H446"
# theme: (background svg paint, defs, stroke paint, extra marks, bg colour for manifest, accent for theme_color)
T = {
 "classic": ("#0E1412", "", "#3ECF8E", "", "#0E1412"),
 "aurora":  ("#060816", '<radialGradient id="g" cx="30%" cy="20%" r="90%"><stop offset="0" stop-color="#2A1F66"/><stop offset="1" stop-color="#060816"/></radialGradient><linearGradient id="s" x1="0" x2="1"><stop offset="0" stop-color="#7C5CFF"/><stop offset="1" stop-color="#22D3EE"/></linearGradient>', "url(#s)", "", "#060816"),
 "paper":   ("#EFEBE4", "", "#FF4B1F", '<circle cx="256" cy="256" r="214" fill="none" stroke="#1A1814" stroke-opacity=".12" stroke-width="3"/>', "#EFEBE4"),
 "orbit":   ("#000000", "", "#C6FF3D", '<circle cx="256" cy="256" r="206" fill="none" stroke="#C6FF3D" stroke-opacity=".28" stroke-width="3"/><circle cx="256" cy="256" r="150" fill="none" stroke="#C6FF3D" stroke-opacity=".14" stroke-width="3"/>', "#000000"),
 "pearl":   ("#B8A2FF", '<linearGradient id="g" x1="0" y1="0" x2="1" y2="1"><stop offset="0" stop-color="#D5C8FF"/><stop offset="1" stop-color="#9B7BFF"/></linearGradient>', "#FFFFFF", "", "#B8A2FF"),
 "cockpit": ("#0A0F10", "", "#3DF5E0", '<g stroke="#3DF5E0" stroke-opacity=".35" stroke-width="6" fill="none" stroke-linecap="round"><path d="M70 120V70H120"/><path d="M392 70H442V120"/><path d="M442 392V442H392"/><path d="M120 442H70V392"/></g>', "#0A0F10"),
}
def svg(theme, maskable):
    bg, defs, stroke, extra, _ = T[theme]
    fill = "url(#g)" if 'id="g"' in defs else bg
    # maskable icons keep the mark inside the central 80% safe zone and the background runs full-bleed
    k = 0.74 if maskable else 1.0
    t = f'translate({256*(1-k):.1f} {256*(1-k):.1f}) scale({k})'
    rx = 0 if maskable else 0
    return (f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 512 512"><defs>{defs}</defs>'
            f'<rect width="512" height="512" rx="{rx}" fill="{fill}"/><g transform="{t}">{extra}'
            f'<path d="{PULSE}" fill="none" stroke="{stroke}" stroke-width="28" stroke-linecap="round" stroke-linejoin="round"/></g></svg>\n')
root = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "static")
os.makedirs(f"{root}/icons", exist_ok=True); os.makedirs(f"{root}/manifests", exist_ok=True)
for th, v in T.items():
    for m in (False, True):
        open(f"{root}/icons/{th}{'-maskable' if m else ''}.svg", "w").write(svg(th, m))
    man = {"name": "Garmin Coach", "short_name": "Coach", "description": "Your personal Garmin coach", "start_url": "/", "scope": "/",
           "display": "standalone", "orientation": "portrait", "background_color": v[4], "theme_color": v[4],
           "icons": [{"src": f"/static/icons/{th}-192.png", "sizes": "192x192", "type": "image/png", "purpose": "any"},
                     {"src": f"/static/icons/{th}-512.png", "sizes": "512x512", "type": "image/png", "purpose": "any"},
                     {"src": f"/static/icons/{th}-maskable-512.png", "sizes": "512x512", "type": "image/png", "purpose": "maskable"}]}
    json.dump(man, open(f"{root}/manifests/{th}.json", "w"), separators=(",", ":"))
