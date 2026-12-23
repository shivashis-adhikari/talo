#!/usr/bin/env python3
"""Draws the TALO marks. Run it to write the SVG files next to this script.

Every mark sits on the same 64-unit square. The ring joins three ribbons, and each app takes the colour
of one of them: Folio is a pair of quote marks, Grid a folded sum sign, Deck a chart in a speech bubble.
"""
import math, pathlib

HERE = pathlib.Path(__file__).parent
f = lambda v: f"{v:.2f}".rstrip("0").rstrip(".")

def gradient(id, stops, x1, y1, x2, y2):
    n = len(stops) - 1
    s = "".join(f'<stop offset="{f(i / n)}" stop-color="{c}"/>' for i, c in enumerate(stops))
    return f'<linearGradient id="{id}" x1="{f(x1)}" y1="{f(y1)}" x2="{f(x2)}" y2="{f(y2)}" gradientUnits="userSpaceOnUse">{s}</linearGradient>'

def soft(id, blur):
    return f'<filter id="{id}" x="-40%" y="-40%" width="180%" height="180%"><feGaussianBlur stdDeviation="{blur}"/></filter>'

REACH = 5.5  # how far a ribbon's shadow falls on the one below
def fade(dark, strength, start=0):
    """Shadow colours, from the edge that casts it outwards. Plain gradients look the same everywhere."""
    return "".join(f'<stop offset="{f(start + (1 - start) * t)}" stop-color="{dark}" stop-opacity="{f(strength * v)}"/>' for t, v in ((0, 1), (.25, .6), (.5, .28), (.75, .08), (1, 0)))

def cap(id, dark, x, y, half, box=None, strength=.6):
    """The shadow around a round end, kept to a box if one is given."""
    r = half + REACH
    bx, by, bw, bh = box or (x - r, y - r, r * 2, r * 2)
    return f'<radialGradient id="{id}" cx="{f(x)}" cy="{f(y)}" r="{f(r)}" gradientUnits="userSpaceOnUse">{fade(dark, strength, half / r)}</radialGradient>', f'<rect x="{f(bx)}" y="{f(by)}" width="{f(bw)}" height="{f(bh)}" fill="url(#{id})"/>'

def svg(title, defs, body):
    return f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 64" role="img"><title>{title}</title><defs>{defs}</defs>{body}</svg>\n'

def suite():
    """Three ribbons in a ring. Each one ends in a round cap lying over the start of the next."""
    c, outer, inner = 32, 29.5, 14
    mid, half = (outer + inner) / 2, (outer - inner) / 2
    at = lambda r, deg: (c + r * math.cos(math.radians(deg)), c + r * math.sin(math.radians(deg)))
    ribbons = [  # where the cap sits, then colours from the tucked-in start to the cap
        ("b", -27, ["#1A37B8", "#2458E6", "#5DB0FF"], "#04283c"),
        ("t", 93, ["#07604F", "#0E9C84", "#5FE8CF"], "#3d1204"),
        ("o", 213, ["#B92B12", "#F0600F", "#FFC084"], "#0a1a5c"),
    ]
    defs, bodies, caps = "", "", ""
    ring = f"M{c - outer} {c}a{outer} {outer} 0 1 1 {outer * 2} 0a{outer} {outer} 0 1 1 {-outer * 2} 0M{c - inner} {c}a{inner} {inner} 0 1 0 {inner * 2} 0a{inner} {inner} 0 1 0 {-inner * 2} 0"
    defs += f'<clipPath id="tr"><path d="{ring}" clip-rule="evenodd"/></clipPath>'
    def ribbon(id, start, end):
        """One piece from start to end, with its round cap, so that no seam can show."""
        p, q, r, s = at(outer, start), at(outer, end), at(inner, end), at(inner, start)
        return f'<path d="M{f(p[0])} {f(p[1])}A{outer} {outer} 0 0 1 {f(q[0])} {f(q[1])}A{f(half)} {f(half)} 0 0 1 {f(r[0])} {f(r[1])}A{inner} {inner} 0 0 0 {f(s[0])} {f(s[1])}Z" fill="url(#t{id})"/>'
    for id, end, colours, dark in ribbons:
        start = end - 120
        (ax, ay), (bx, by) = at(mid, start + 14), at(mid, end + 12)
        defs += gradient(f"t{id}", colours, ax, ay, bx, by)
        bodies += ribbon(id, start - 4, end)
        # The shadow falls only on the ribbon ahead, never on the ribbon that casts it.
        (x1, y1), (x2, y2), (x3, y3), (x4, y4) = at(5, end), at(40, end), at(48, end + 40), at(5, end + 80)
        defs += f'<clipPath id="{id}s" clip-path="url(#tr)"><path d="M{f(x1)} {f(y1)}L{f(x2)} {f(y2)}L{f(x3)} {f(y3)}L{f(x4)} {f(y4)}Z"/></clipPath>'
        paint, shadow = cap(f"{id}z", dark, *at(mid, end), half)
        defs += paint
        caps += f'<g clip-path="url(#{id}s)">{shadow}</g>' + ribbon(id, end - 50, end)
    return svg("TALO", defs, bodies + caps)

BLUE, TEAL, ORANGE = ["#1A37B8", "#2458E6", "#5DB0FF"], ["#07604F", "#0E9C84", "#5FE8CF"], ["#B92B12", "#F0600F", "#FFC084"]

def solid(id, d, colours, ends):
    """A shape in one colour ramp, with a thin line of light along its upper left edge."""
    light = f'<linearGradient id="{id}l" x1="0" y1="0" x2=".55" y2="1"><stop offset="0" stop-color="#fff" stop-opacity=".38"/><stop offset=".5" stop-color="#fff" stop-opacity="0"/></linearGradient><clipPath id="{id}c"><path d="{d}"/></clipPath>'
    return gradient(id, colours, *ends) + light, f'<path d="{d}" fill="url(#{id})"/><path d="{d}" fill="none" stroke="url(#{id}l)" stroke-width="1.1" clip-path="url(#{id}c)"/>'

def mark(title, *pieces):
    return svg(title, "".join(p[0] for p in pieces), "".join(p[1] for p in pieces))

def folio():
    dark, mid, light = BLUE
    quote = lambda x: f"M{x} 23A13.5 13.5 0 0 1 {x + 27} 23V31C{x + 27} 44 {x + 20} 52 {x + 10} 55.5A3.6 3.6 0 0 1 {x + 7} 49C{x + 11} 46 {x + 13} 42.5 {x + 13.5} 36.5A13.5 13.5 0 0 1 {x} 23Z"
    return mark("TALO Folio", solid("fa", quote(4), [light, "#3F86F5", dark], (8, 10, 28, 56)), solid("fb", quote(33), ["#3F86F5", mid, "#14298F"], (36, 10, 56, 56)))

def grid():
    dark, mid, light = TEAL
    top, foot = "M24 5H46A7 7 0 0 1 53 12V14A7 7 0 0 1 46 21H36Z", "M24 59H46A7 7 0 0 0 53 52V50A7 7 0 0 0 46 43H36Z"
    def under(id, d, x, y, way):
        """The shadow the fold leaves on the arm behind it, square to the edge that casts it."""
        return f'<linearGradient id="{id}" x1="{x}" y1="{y}" x2="{f(x + 5.45)}" y2="{f(y - way * 3.53)}" gradientUnits="userSpaceOnUse">{fade("#00221c", .5)}</linearGradient>', f'<path d="{d}" fill="url(#{id})"/>'
    fold = "M13 5H30.5L46.2 29.23A5.1 5.1 0 0 1 46.2 34.77L30.5 59H13A5 5 0 0 1 8.8 51.27L20.4 33.63A3 3 0 0 0 20.4 30.37L8.8 12.73A5 5 0 0 1 13 5Z"
    return mark("TALO Grid", solid("ga", top, [light, "#2BC2A6"], (30, 5, 53, 22)), solid("gb", foot, [dark, "#054A3E"], (30, 58, 53, 44)),
        under("gs", top, 30.5, 5, 1), under("gt", foot, 30.5, 59, -1), solid("gc", fold, ["#2BC2A6", mid, dark], (16, 6, 30, 58)))

def deck():
    dark, mid, light = ORANGE
    bubble = "M14 5H50A10 10 0 0 1 60 15V37A10 10 0 0 1 50 47H34L20.5 58A3 3 0 0 1 15.6 55.7V47H14A10 10 0 0 1 4 37V15A10 10 0 0 1 14 5Z"
    bars = [(17, 27), (28, 20), (39, 13)]
    shadow = "".join(f'<rect x="{f(x - g)}" y="{f(y - g + 1.5)}" width="{f(8 + 2 * g)}" height="{f(38 - y + 2 * g)}" rx="{f(3 + g)}"/>' for x, y in bars for g in (.2 * k for k in range(17)))
    return mark("TALO Deck", solid("da", bubble, ["#FA8A3C", mid, dark], (8, 6, 56, 56)), ("", f'<g fill="#3a0a02" fill-opacity=".028">{shadow}</g>'),
        (gradient("db", ["#FFFFFF", "#FFE3C6"], 28, 13, 36, 40), '<g fill="url(#db)">' + "".join(f'<rect x="{x}" y="{y}" width="8" height="{38 - y}" rx="3"/>' for x, y in bars) + "</g>"))

def app_icon():
    """The ring on the light rounded square that desktop icons sit on."""
    inner = suite().split(">", 1)[1].rsplit("</svg>", 1)[0].replace("<title>TALO</title>", "")
    defs = gradient("ib", ["#FFFFFF", "#E9EDF3"], 32, 6, 32, 58) + soft("is", .7)
    plate = lambda extra: f'<rect x="6.25" y="6.25" width="51.5" height="51.5" rx="11.6" {extra}/>'
    return svg("TALO", defs, f'<g transform="translate(0 .7)">{plate("""fill="#0b1524" opacity=".3" filter="url(#is)" """)}</g>{plate("""fill="url(#ib)" """)}<g transform="translate(13.4 13.4) scale(.58125)">{inner}</g>')

if __name__ == "__main__":
    for name, draw in (("talo", suite), ("folio", folio), ("grid", grid), ("deck", deck), ("app-icon", app_icon)):
        (HERE / f"{name}.svg").write_text(draw())
