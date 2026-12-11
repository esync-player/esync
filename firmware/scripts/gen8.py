#!/usr/bin/env python3
"""Generate eight original Rockbox themes for iPod Classic (320x240).
Rules: keep the top-left corner (~40x32 px, damaged on the tested unit's screen) free of information,
no backdrops (RAM), images small, magenta ff00ff = transparent."""
import math, os, shutil
from PIL import Image, ImageDraw

ROOT = os.environ.get("THEMES") or os.path.normpath(os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "themes"))
FONTS = f"{ROOT}/_fonts"
MAG = (255, 0, 255)

def hx(c):
    c = c.lstrip('#'); return tuple(int(c[i:i+2], 16) for i in (0, 2, 4))

def rr(x, y, w, h, r, col):
    """Rounded rectangle as %dr rows (drawn immediately, so text can sit on top)."""
    out = []
    r = min(r, h // 2, w // 2)
    for i in range(r):
        d = r - i - 0.5
        ins = int(round(r - math.sqrt(max(r * r - d * d, 0))))
        out.append(f"%dr({x+ins},{y+i},{w-2*ins},1,{col})")
        out.append(f"%dr({x+ins},{y+h-1-i},{w-2*ins},1,{col})")
    if h - 2 * r > 0:
        out.append(f"%dr({x},{y+r},{w},{h-2*r},{col})")
    return "".join(out)

def box(x, y, w, h, col, t=1):
    """Outline rectangle from %dr lines."""
    return (f"%dr({x},{y},{w},{t},{col})%dr({x},{y+h-t},{w},{t},{col})"
            f"%dr({x},{y},{t},{h},{col})%dr({x+w-t},{y},{t},{h},{col})")

def vp(x, y, w, h, font='-', fg=None, bg=None, label=None):
    s = f"%Vl({label},{x},{y},{w},{h},{font})" if label else f"%V({x},{y},{w},{h},{font})"
    if fg: s += f"\n%Vf({fg})"
    if bg: s += f"\n%Vb({bg})"
    return s

TITLE = "%?if(%cs,=,2)<Now Playing|%?Lt<%Lt|Rockbox>>"
T_TITLE = "%?it<%it|%fn>"
T_ARTIST = "%?ia<%ia|%?d(2)<%d(2)|Unknown artist>>"
T_ALBUM = "%?id<%id|%?d(1)<%d(1)|Unknown album>>"
PLAYSTATE = "%?mp<Stopped|Playing|Paused|Seeking|Seeking>"

class Theme:
    def __init__(self, key, name):
        self.key, self.name = key, name
        self.base = f"{ROOT}/{key}/.rockbox"
        self.imgdir = f"{self.base}/wps/{key}"
        shutil.rmtree(f"{ROOT}/{key}", ignore_errors=True)
        for d in ("themes", "wps", "fonts", f"wps/{key}"):
            os.makedirs(f"{self.base}/{d}", exist_ok=True)
        self.fonts = set()

    def font(self, f):
        self.fonts.add(f); return f

    def img(self, fname, im):
        im.convert("RGB").save(f"{self.imgdir}/{fname}", "BMP")

    def write(self, cfg, sbs, wps):
        for f in self.fonts:
            if os.path.exists(f"{FONTS}/{f}"):
                shutil.copy(f"{FONTS}/{f}", f"{self.base}/fonts/{f}")
        head = (f"wps: /.rockbox/wps/{self.key}.wps\nsbs: /.rockbox/wps/{self.key}.sbs\n"
                "backdrop: -\niconset: -\nviewers iconset: -\nui viewport: -\nstatusbar: top\n"
                "show icons: off\nlist separator height: off\nshow path in browser: off\n"
                "album art: prefer image file\nscroll step: 2\nscroll speed: 15\nscroll delay: 1200\n")
        open(f"{self.base}/themes/{self.name}.cfg", "w").write(f"# {self.name}\n" + head + cfg.strip() + "\n")
        open(f"{self.base}/wps/{self.key}.sbs", "w").write(sbs.strip() + "\n")
        open(f"{self.base}/wps/{self.key}.wps", "w").write(wps.strip() + "\n")

def new(size, col=MAG):
    im = Image.new("RGB", size, col); return im, ImageDraw.Draw(im)

# ---------------------------------------------------------------- 1. Phosphor
def phosphor():
    t = Theme("Phosphor", "Phosphor")
    G, DIM, BG, BAR = "39ff7a", "1f8a45", "040a06", "0f3a1c"
    f16, f12, f16b = t.font("16-Terminus.fnt"), t.font("12-Terminus.fnt"), t.font("16-Terminus-Bold.fnt")
    cfg = f"""font: /.rockbox/fonts/16-Terminus.fnt
foreground color: {G}
background color: {BG}
selector type: bar (color)
line selector start color: {G}
line selector end color: {G}
line selector text color: {BG}
scrollbar: right
scrollbar width: 3"""
    sbs = f"""# Phosphor: terminal, status line at the bottom (tmux-style)
%wd
%Fl(2,{f12},96)
{vp(0,0,320,30,'-')}
%dr(0,0,-,-,{BG})
{vp(44,8,268,16,2,DIM,BG)}
%ar%s~/rockbox/%?if(%cs,=,2)<now-playing|%?Lt<%Lt|menu>> $
{vp(0,222,320,18,'-')}
%dr(0,0,-,-,{BAR})
%dr(0,0,52,18,{G})
{vp(4,224,46,14,2,BG,G)}
%ac%?mp<stop|play|pause|seek|seek>
{vp(58,224,140,14,2,G,BAR)}
%s{TITLE}
{vp(200,224,116,14,2,G,BAR)}
%arbat %bl%%  %cH:%cM
%Vi(-,8,32,306,188,1)"""
    bar = "".join(f"%?if(%px,>=,{i*5})<=|->" for i in range(1, 21))
    wps = f"""# Phosphor: Now Playing
%we
%Fl(3,{f16},256)
%Fl(4,{f16b},128)
%Fl(5,{f12},96)
{vp(16,34,296,18,5,DIM,BG)}
$ now-playing --verbose
{vp(16,56,80,18,3,DIM,BG)}
title
{vp(96,56,216,18,4,G,BG)}
%s{T_TITLE}
{vp(16,76,80,18,3,DIM,BG)}
artist
{vp(96,76,216,18,3,G,BG)}
%s{T_ARTIST}
{vp(16,96,80,18,3,DIM,BG)}
album
{vp(96,96,216,18,3,G,BG)}
%s{T_ALBUM}
{vp(16,116,80,18,3,DIM,BG)}
format
{vp(96,116,216,18,3,G,BG)}
%fc %?fb<%fb kbps|> %?iy<%iy|>
{vp(16,136,80,18,3,DIM,BG)}
track
{vp(96,136,216,18,3,G,BG)}
%pp/%pe %?ps<[shuffle]|>
{vp(16,164,296,18,3,G,BG)}
[{bar}]
{vp(16,184,296,18,3,G,BG)}
%pc / %pt  %?mv<vol %pv dB|-%pr left>
{vp(16,202,296,18,3,G,BG)}
%?mp<$ |$ |$ |$ |$ >%t(0.5)_;%t(0.5) """
    t.write(cfg, sbs, wps)

# ---------------------------------------------------------------- 2. Broadsheet
def broadsheet():
    t = Theme("Broadsheet", "Broadsheet")
    P, INK, RED, MUTE, RULE = "f2ead8", "1b1916", "b3261e", "6e665a", "c9bfa9"
    hd, body, lst, it = (t.font("22-DejaVuSerif-Bold.fnt"), t.font("15-PlexSerif.fnt"),
                         t.font("18-PlexSerif.fnt"), t.font("14-PlexSerif-Italic.fnt"))
    im, d = new((8, 8), hx(P)); d.rectangle([1, 1, 6, 6], fill=hx(RED)); t.img("bullet.bmp", im)
    cfg = f"""font: /.rockbox/fonts/{lst}
foreground color: {INK}
background color: {P}
selector type: bar (color)
line selector start color: {P}
line selector end color: {P}
line selector text color: {RED}
scrollbar: off"""
    sbs = f"""# Broadsheet: newspaper masthead
%wd
%Fl(2,{hd},128)
%Fl(3,{it},96)
%Fl(4,{lst},256)
%xl(B,bullet.bmp,0,0)
{vp(0,0,320,48,'-')}
%dr(0,0,-,-,{P})
%dr(12,31,296,2,{INK})
%dr(12,35,296,1,{INK})
{vp(48,4,224,26,2,INK,P)}
%ac%s{TITLE}
{vp(160,37,148,16,3,MUTE,P)}
%ar%cl:%cM %cp, battery %bl%%
%Vi(-,12,56,296,-,4)
%Lb(item,296,26)
{vp(0,9,8,8,'-',label='item')}
%?Lc<%xd(B)>
{vp(16,2,280,22,4,INK,P,label='item')}
%?Lc<%s%LT|%LT>
{vp(16,25,280,1,'-',label='item')}
%dr(0,0,-,-,{RULE})"""
    wps = f"""# Broadsheet: Now Playing as a front page
%we
%Fl(5,{hd},128)
%Fl(6,{body},192)
%Fl(7,{it},96)
%Cl(0,0,96,96,c,c)
{vp(16,50,288,16,7,RED,P)}
Now Playing, track %pp of %pe
{vp(16,68,288,26,5,INK,P)}
%s{T_TITLE}
{vp(16,96,288,18,7,MUTE,P)}
%sBy {T_ARTIST}
{vp(16,117,288,1,'-')}
%dr(0,0,-,-,{INK})
{vp(16,124,98,98,'-')}
%dr(0,0,-,-,{INK})
{vp(17,125,96,96,'-')}
%Cd
{vp(126,124,178,20,6,INK,P)}
%sFrom {T_ALBUM}
{vp(126,144,178,20,6,MUTE,P)}
%?iy<Released %iy|>%?ig< in %ig|>
{vp(126,164,178,20,6,MUTE,P)}
%?Fn<%t(5)%fc %?fb<%fb kbps|>;%t(4)%sNext: %?It<%It|%Fn>|%fc %?fb<%fb kbps|>>
{vp(126,196,178,3,'-',RED,RULE)}
%pb(0,0,178,3,noborder)
{vp(126,204,80,16,7,INK,P)}
%?mv<Volume|%pc>
{vp(210,204,94,16,7,INK,P)}
%ar%?mv<%pv dB|-%pr>"""
    t.write(cfg, sbs, wps)

# ---------------------------------------------------------------- 3. Nightdrive
def nightdrive():
    t = Theme("Nightdrive", "Nightdrive")
    BG, PINK, CYAN, ORA, TXT, MUTE, TRK = "150a30", "ff3ea5", "2de2e6", "ff9e3d", "ffe6ff", "a58fd0", "3a2a6a"
    big, mid, sm = t.font("24-URWGothic-Demi.fnt"), t.font("18-URWGothic-Demi.fnt"), t.font("16-URWGothic-Book.fnt")
    # sunset: striped half disc, gradient orange -> pink
    W, H = 120, 56
    im, d = new((W, H), hx(BG))
    for y in range(H):
        k = y / H
        col = tuple(int(hx(ORA)[i] * (1 - k) + hx(PINK)[i] * k) for i in range(3))
        half = math.sqrt(max((W / 2) ** 2 - (H - y) ** 2 * (W / 2 / H) ** 2 * 1.0, 0))
        band = (y > H * 0.45) and ((y // 4) % 2 == 1) and (y % 4 >= 4 - int(1 + 3 * (y - H * 0.45) / (H * 0.55)))
        if not band:
            d.line([(W / 2 - half, y), (W / 2 + half, y)], fill=col)
    t.img("sun.bmp", im)
    # perspective grid floor
    W, H = 320, 48
    im, d = new((W, H), hx(BG))
    d.line([(0, 0), (W, 0)], fill=hx(CYAN))
    for i in range(1, 9):
        y = int(H * (i / 8) ** 1.7)
        d.line([(0, y), (W, y)], fill=hx("7a2a8a"))
    for i in range(-12, 13):
        d.line([(W / 2 + i * 8, 0), (W / 2 + i * 60, H)], fill=hx("7a2a8a"))
    t.img("grid.bmp", im)
    cfg = f"""font: /.rockbox/fonts/{mid}
foreground color: {TXT}
background color: {BG}
selector type: bar (gradient)
line selector start color: {PINK}
line selector end color: {ORA}
line selector text color: {BG}
scrollbar: right
scrollbar width: 3"""
    sbs = f"""# Nightdrive: synthwave
%wd
%Fl(2,{mid},128)
%Fl(3,{sm},96)
{vp(0,0,320,34,'-')}
%dr(0,0,-,-,{BG})
%dr(40,30,240,2,{PINK})
%dr(40,32,240,1,{CYAN})
{vp(48,6,224,22,2,PINK,BG)}
%ac%s{TITLE}
{vp(256,8,60,18,3,CYAN,BG)}
%ar%cH:%cM
%Vi(-,8,40,306,-,1)"""
    wps = f"""# Nightdrive: Now Playing
%we
%Fl(4,{big},128)
%Fl(5,{sm},128)
%Fl(6,{mid},64)
%xl(S,sun.bmp,0,0)
%xl(G,grid.bmp,0,0)
%Cl(0,0,84,84,c,c)
{vp(14,40,88,88,'-')}
%dr(0,0,-,-,{CYAN})
{vp(16,42,84,84,'-')}
%Cd
{vp(114,42,194,26,4,TXT,BG)}
%s{T_TITLE}
{vp(114,72,194,20,5,CYAN,BG)}
%s{T_ARTIST}
{vp(114,94,194,20,5,MUTE,BG)}
%s{T_ALBUM}
{vp(114,114,194,18,5,ORA,BG)}
%?Fn<%t(5)%pp / %pe;%t(4)%snext %?It<%It|%Fn>|%pp / %pe>
{vp(100,136,120,56,'-')}
%xd(S)
{vp(14,170,80,18,6,PINK,BG)}
%?mv<vol|%pc>
{vp(226,170,80,18,6,PINK,BG)}
%ar%?mv<%pv dB|-%pr>
{vp(0,190,320,2,'-',CYAN,TRK)}
%pb(0,0,320,2,noborder)
{vp(0,192,320,48,'-')}
%xd(G)"""
    t.write(cfg, sbs, wps)

# ---------------------------------------------------------------- 4. Side A
def side_a():
    t = Theme("SideA", "Side A")
    BG, BODY, EDGE, LABEL, ORA, BRN, INK, WIN = "26211d", "d9cdb4", "b5a88c", "f6f0e2", "e07a2f", "7a4b2a", "3a2a1e", "1c1815"
    bold, reg, lst, dig = (t.font("18-RobotoCond-Bold.fnt"), t.font("16-RobotoCond.fnt"),
                           t.font("18-RobotoCond.fnt"), t.font("22-RobotoCond-Bold-Digits.fnt"))
    # reel frames: 3 frames, 6 spokes rotated 0/20/40 degrees
    R = 30
    im, d = new((R, R * 3))
    for f in range(3):
        oy = f * R; c = (R / 2 - 0.5, oy + R / 2 - 0.5)
        d.ellipse([0, oy, R - 1, oy + R - 1], fill=hx("f2ece0"))
        d.ellipse([c[0] - 6, c[1] - 6, c[0] + 6, c[1] + 6], fill=hx(WIN))
        for k in range(6):
            a = math.radians(f * 20 + k * 60)
            d.line([(c[0] + 6 * math.cos(a), c[1] + 6 * math.sin(a)),
                    (c[0] + 13 * math.cos(a), c[1] + 13 * math.sin(a))], fill=hx(BRN), width=3)
        d.ellipse([c[0] - 3, c[1] - 3, c[0] + 3, c[1] + 3], fill=hx("f2ece0"))
    t.img("reel.bmp", im)
    im, d = new((6, 6)); d.ellipse([0, 0, 5, 5], fill=hx("8a7d66")); d.line([(1, 4), (4, 1)], fill=hx(INK)); t.img("screw.bmp", im)
    cfg = f"""font: /.rockbox/fonts/{lst}
foreground color: {LABEL}
background color: {BG}
selector type: bar (color)
line selector start color: {ORA}
line selector end color: {ORA}
line selector text color: {INK}
scrollbar: right
scrollbar width: 4"""
    sbs = f"""# Side A: cassette deck
%wd
%Fl(2,{bold},128)
%Fl(3,{reg},96)
%Fl(4,{lst},256)
{vp(0,0,320,36,'-')}
%dr(0,0,-,-,{BG})
%dr(0,30,320,3,{ORA})
%dr(0,33,320,3,{BRN})
{vp(48,6,200,22,2,LABEL,BG)}
%s{TITLE}
{vp(250,8,62,18,3,ORA,BG)}
%ar%bl%%
%Vi(-,8,42,304,-,4)"""
    # cassette shell (immediate draws so the label text can sit on top)
    shell = rr(16, 40, 288, 150, 10, EDGE) + rr(18, 42, 284, 146, 9, BODY)
    label = rr(34, 50, 252, 92, 6, LABEL) + f"%dr(34,58,252,8,{ORA})%dr(34,66,252,6,{BRN})"
    lines = "".join(f"%dr(44,{y},232,1,{'d8cfbd'})" for y in (95, 117))
    window = rr(98, 116, 124, 40, 8, WIN) + f"%dr(122,128,76,16,{'5a4030'})"
    trap = rr(70, 160, 180, 30, 6, EDGE)
    wps = f"""# Side A: Now Playing as a cassette
%we
%Fl(5,{bold},128)
%Fl(6,{reg},128)
%Fl(7,{dig},32)
%xl(L,reel.bmp,0,0,3)
%xl(R,reel.bmp,0,0,3)
%xl(a,screw.bmp,0,0)
%xl(b,screw.bmp,0,0)
%xl(c,screw.bmp,0,0)
%xl(d,screw.bmp,0,0)
{vp(0,36,320,160,'-')}
%dr(0,0,-,-,{BG})
{vp(0,0,320,240,'-')}
{shell}
{label}
{lines}
{window}
{trap}
{vp(40,74,200,20,5,INK,LABEL)}
%s{T_TITLE}
{vp(244,74,38,20,5,ORA,LABEL)}
%arA
{vp(44,98,232,18,6,INK,LABEL)}
%s{T_ARTIST}
{vp(44,120,46,18,6,BRN,LABEL)}
%pp/%pe
{vp(230,120,50,18,6,BRN,LABEL)}
%ar%pt
{vp(106,121,30,30,'-')}
%?mp<%xd(La)|%t(0.2)%xd(La);%t(0.2)%xd(Lb);%t(0.2)%xd(Lc)|%xd(La)|%xd(La)|%xd(La)>
{vp(184,121,30,30,'-')}
%?mp<%xd(Ra)|%t(0.2)%xd(Ra);%t(0.2)%xd(Rb);%t(0.2)%xd(Rc)|%xd(Ra)|%xd(Ra)|%xd(Ra)>
{vp(24,48,6,6,'-')}
%xd(a)
{vp(290,48,6,6,'-')}
%xd(b)
{vp(24,178,6,6,'-')}
%xd(c)
{vp(290,178,6,6,'-')}
%xd(d)
{vp(16,200,96,30,'-')}
{rr(0,0,96,30,4,'0d0b0a')}
{vp(20,203,88,24,7,ORA,'0d0b0a')}
%ac%pc
{vp(122,206,182,6,'-',ORA,'4a3f35')}
%pb(0,0,182,6,noborder)
{vp(122,216,182,18,6,LABEL,BG)}
%?mp<STOP|PLAY|PAUSE|SEEK|SEEK>%?ps<  SHUFFLE|>
{vp(122,216,182,18,6,EDGE,BG)}
%ar%?mv<%pv dB|-%pr>"""
    t.write(cfg, sbs, wps)

# ---------------------------------------------------------------- 5. Blueprint
def blueprint():
    t = Theme("Blueprint", "Blueprint")
    BG, MINOR, MAJOR, W, CYAN, DIMC = "0d3a78", "164a8e", "2463b0", "eaf2ff", "8fd3ff", "9fb7d9"
    s14, s16, b18 = t.font("14-PlexMono.fnt"), t.font("16-PlexMono.fnt"), t.font("18-PlexMono-Bold.fnt")
    def grid(x0, y0, w, h):
        g = []
        for x in range(0, w, 16):
            g.append(f"%dr({x},0,1,{h},{MAJOR if (x0+x)%64==0 else MINOR})")
        for y in range(0, h, 16):
            g.append(f"%dr(0,{y},{w},1,{MAJOR if (y0+y)%64==0 else MINOR})")
        return "".join(g)
    # ruler with ticks under the progress bar
    im, d = new((272, 8), hx(BG))
    for i in range(0, 272, 4):
        hgt = 7 if i % 68 == 0 else (4 if i % 17 == 0 else 2)
        d.line([(i, 0), (i, hgt)], fill=hx(DIMC))
    d.line([(271, 0), (271, 7)], fill=hx(DIMC))
    t.img("ruler.bmp", im)
    cfg = f"""font: /.rockbox/fonts/{s16}
foreground color: {W}
background color: {BG}
selector type: bar (color)
line selector start color: {MAJOR}
line selector end color: {MAJOR}
line selector text color: ffffff
scrollbar: right
scrollbar width: 3"""
    sbs = f"""# Blueprint: title block in the top-right like a drawing sheet
%wd
%Fl(2,{s14},128)
%Fl(3,{b18},128)
%?if(%cs,=,2)<|%Vd(g)>
{vp(0,0,320,42,'-')}
%dr(0,0,-,-,{BG})
{grid(0,0,320,42)}
{box(140,2,176,38,W)}
%dr(140,20,176,1,{W})
%dr(264,20,1,19,{W})
{vp(144,3,168,16,2,W,BG)}
%s{TITLE}
{vp(144,22,118,16,2,DIMC,BG)}
SCALE 1:1 BAT %bl%%
{vp(266,22,48,16,2,W,BG)}
%ar%cH%cM
{vp(0,42,320,198,'-',label='g')}
%dr(0,0,-,-,{BG})
{grid(0,42,320,198)}
%Vi(-,12,46,300,-,1)"""
    wps = f"""# Blueprint: Now Playing as a technical drawing
%we
%Fl(4,{b18},128)
%Fl(5,{s14},192)
%xl(R,ruler.bmp,0,0)
%Cl(0,0,104,104,c,c)
{vp(0,42,320,198,'-')}
%dr(0,0,-,-,{BG})
{grid(0,42,320,198)}
{vp(16,48,108,108,'-')}
%dr(0,0,-,-,{W})
{vp(18,50,104,104,'-')}
%Cd
{vp(16,160,108,9,'-')}
%dr(0,4,108,1,{CYAN})%dr(0,0,1,9,{CYAN})%dr(107,0,1,9,{CYAN})
{vp(16,170,108,14,5,CYAN,BG)}
%acFIG. 1  COVER
{vp(134,48,172,1,'-')}
%dr(0,0,-,-,{W})
{vp(134,52,172,22,4,W,BG)}
%s{T_TITLE}
{vp(134,76,172,1,'-')}
%dr(0,0,-,-,{DIMC})
{vp(134,80,60,16,5,DIMC,BG)}
ARTIST
{vp(196,80,110,16,5,W,BG)}
%s{T_ARTIST}
{vp(134,98,60,16,5,DIMC,BG)}
ALBUM
{vp(196,98,110,16,5,W,BG)}
%s{T_ALBUM}
{vp(134,116,60,16,5,DIMC,BG)}
YEAR
{vp(196,116,110,16,5,W,BG)}
%?iy<%iy|n/a>
{vp(134,134,60,16,5,DIMC,BG)}
SPEC
{vp(196,134,110,16,5,W,BG)}
%fc %?fb<%fb|>
{vp(134,152,60,16,5,DIMC,BG)}
PART
{vp(196,152,110,16,5,W,BG)}
%pp of %pe
{vp(24,196,272,4,'-',CYAN,MINOR)}
%pb(0,0,272,4,noborder)
{vp(24,201,272,8,'-')}
%xd(R)
{vp(24,212,130,16,5,W,BG)}
T+ %pc
{vp(166,212,130,16,5,W,BG)}
%ar%?mv<VOL %pv dB|T- %pr>"""
    t.write(cfg, sbs, wps)

# ---------------------------------------------------------------- 6. Grid
def grid_theme():
    t = Theme("Grid", "Grid")
    W, K, RED, G = "ffffff", "111111", "e3000f", "8a8a8a"
    b26, b20, huge, r16, r18 = (t.font("26-Spartan-Bold.fnt"), t.font("20-Spartan-Bold.fnt"),
                                t.font("70-Spartan-Black-Digits.fnt"), t.font("16-Lato.fnt"), t.font("18-Lato.fnt"))
    cfg = f"""font: /.rockbox/fonts/{b20}
foreground color: {K}
background color: {W}
selector type: bar (color)
line selector start color: {RED}
line selector end color: {RED}
line selector text color: {W}
scrollbar: off"""
    sbs = f"""# Grid: Swiss poster, title at the bottom, top-left kept empty
%wd
%Fl(2,{b26},128)
%Fl(3,{r16},96)
{vp(0,0,320,34,'-')}
%dr(0,0,-,-,{W})
%dr(292,10,16,16,{RED})
{vp(0,196,320,44,'-')}
%dr(0,0,-,-,{W})
%dr(16,0,288,3,{K})
{vp(16,206,200,30,2,K,W)}
%s{TITLE}
{vp(216,212,88,20,3,G,W)}
%ar%cH:%cM  %bl
%Vi(-,16,34,288,160,1)"""
    wps = f"""# Grid: Now Playing
%we
%Fl(4,{huge},16)
%Fl(5,{b20},128)
%Fl(6,{r16},128)
%Fl(7,{r18},64)
%Cl(0,0,96,96,c,c)
{vp(180,36,128,56,4,RED,W)}
%ar%pp
{vp(16,44,160,22,5,K,W)}
%s{T_TITLE}
{vp(16,68,160,20,6,K,W)}
%s{T_ARTIST}
{vp(16,88,160,20,6,G,W)}
%s{T_ALBUM}
{vp(16,112,96,96,'-')}
%Cd
{vp(128,112,176,22,5,K,W)}
%?mv<%pv dB|%pc>
{vp(128,136,176,20,6,G,W)}
%?mv<volume|of %pt · track %pp/%pe>
{vp(128,160,176,20,6,G,W)}
%?Fn<%snext: %?It<%It|%Fn>|>
{vp(128,186,176,6,'-',RED,"e6e6e6")}
%pb(0,0,176,6,noborder)"""
    t.write(cfg, sbs, wps)

# ---------------------------------------------------------------- 7. Pixel Quest
def pixel_quest():
    t = Theme("PixelQuest", "Pixel Quest")
    BG, BOX, EDGE, EDGE2, W, Y, GRN, RED, MUTE = "0b0b1e", "15154a", "ffffff", "4a5cff", "ffffff", "ffd23a", "52e05a", "ff4a5a", "9aa0ff"
    snap20, jack = t.font("20-Artwiz-Snap.fnt"), t.font("16-Jackash.fnt")
    # heart icons: 2 frames (full, empty), 11x10 pixel art
    HEART = ["01100110", "11111111", "11111111", "11111111", "01111110", "00111100", "00011000"]
    im, d = new((16, 28))
    for f in range(2):
        for y, row in enumerate(HEART):
            for x, ch in enumerate(row):
                if ch == "1":
                    col = hx(RED) if f == 0 else hx("3a3a66")
                    d.rectangle([x * 2, f * 14 + y * 2, x * 2 + 1, f * 14 + y * 2 + 1], fill=col)
    t.img("heart.bmp", im)
    CUR = ["1000", "1100", "1110", "1111", "1110", "1100", "1000"]
    im, d = new((8, 14))
    for y, row in enumerate(CUR):
        for x, ch in enumerate(row):
            if ch == "1": d.rectangle([x * 2, y * 2, x * 2 + 1, y * 2 + 1], fill=hx(W))
    t.img("cursor.bmp", im)
    def frame(x, y, w, h):
        return (f"%dr({x},{y},{w},{h},{EDGE2})%dr({x+2},{y+2},{w-4},{h-4},{EDGE})"
                f"%dr({x+4},{y+4},{w-8},{h-8},{BOX})")
    hearts = "\n".join(
        f"{vp(176+i*18,6,16,14,'-')}\n%?if(%bl,>,{i*20})<%xd({c}a)|%xd({c}b)>"
        for i, c in enumerate("HIJKL"))
    loads = "\n".join(f"%xl({c},heart.bmp,0,0,2)" for c in "HIJKL")
    cfg = f"""font: /.rockbox/fonts/{jack}
foreground color: {W}
background color: {BOX}
selector type: bar (color)
line selector start color: {BOX}
line selector end color: {BOX}
line selector text color: {Y}
scrollbar: off"""
    sbs = f"""# Pixel Quest: 8-bit RPG menus
%wd
%Fl(2,{snap20},96)
%Fl(3,{jack},256)
{loads}
%xl(C,cursor.bmp,0,0)
%?if(%cs,=,2)<|%Vd(m)>
{vp(0,0,320,58,'-')}
%dr(0,0,-,-,{BG})
{frame(40,24,264,30)}
{vp(0,58,320,182,'-',label='m')}
%dr(0,0,-,-,{BG})
{frame(16,0,288,178)}
{hearts}
{vp(270,6,46,14,3,Y,BG)}
%ar%cH:%cM
{vp(48,30,248,18,2,W,BOX)}
%ac%s{TITLE}
%Vi(-,24,66,272,164,3)
%Lb(item,272,20)
{vp(2,3,8,14,'-',label='item')}
%?Lc<%t(0.4)%xd(C);%t(0.2)>
{vp(16,2,252,18,3,W,BOX,label='item')}
%?Lc<%s%LT|%LT>"""
    seg = "".join(f"%?if(%px,>=,{i*10})<||>" for i in range(1, 2))
    wps = f"""# Pixel Quest: Now Playing
%we
%Fl(4,{snap20},128)
%Fl(5,{jack},128)
%Cl(0,0,96,96,c,c)
{vp(0,58,320,182,'-')}
%dr(0,0,-,-,{BG})
{frame(16,2,112,112)}
{frame(134,2,170,112)}
{frame(16,118,288,60)}
{vp(24,68,96,96,'-')}
%Cd
{vp(144,70,150,18,5,Y,BOX)}
%sBY
{vp(144,86,150,18,5,W,BOX)}
%s{T_ARTIST}
{vp(144,106,150,18,5,Y,BOX)}
FROM
{vp(144,122,150,18,5,W,BOX)}
%s{T_ALBUM}
{vp(144,144,150,18,5,MUTE,BOX)}
LV %pp/%pe
{vp(26,184,268,20,4,W,BOX)}
%s{T_TITLE}
{vp(26,208,36,16,5,Y,BOX)}
EXP
{vp(64,211,150,8,'-',GRN,"2a2a5a")}
%pb(0,0,150,8,noborder)
{vp(218,208,78,16,5,W,BOX)}
%ar%?mv<%pv|-%pr>"""
    t.write(cfg, sbs, wps)

# ---------------------------------------------------------------- 8. Late Night
def late_night():
    t = Theme("LateNight", "Late Night")
    BG, GOLD, CREAM, MUTE, TRK, SEL = "121010", "c9a45c", "efe6d6", "8c7f6e", "3a332a", "2e261c"
    ital, l16, l14, r18 = (t.font("24-P052-Italic.fnt"), t.font("16-Lato-Light.fnt"),
                           t.font("14-Lato-Light.fnt"), t.font("18-Lato.fnt"))
    # spinning record: 4 frames, 136x136, transparent centre so the cover shows through
    S, N = 136, 4
    im, d = new((S, S * N))
    for f in range(N):
        oy = f * S; cx, cy = S / 2 - 0.5, oy + S / 2 - 0.5
        d.ellipse([0, oy, S - 1, oy + S - 1], fill=hx("0b0a0a"))
        for r in range(30, 67, 3):
            d.ellipse([cx - r, cy - r, cx + r, cy + r], outline=hx("1d1b1a"))
        for k in (0, 2):  # two opposite glints rotate 22.5 deg per frame
            a0 = f * 22.5 + k * 90 + 30
            d.pieslice([2, oy + 2, S - 3, oy + S - 3], a0, a0 + 14, fill=hx("1c1a18"))
        for r in range(30, 67, 3):
            d.arc([cx - r, cy - r, cx + r, cy + r], 0, 360, fill=hx("1d1b1a"))
        d.ellipse([cx - 28, cy - 28, cx + 28, cy + 28], fill=MAG)
        d.ellipse([cx - 30, cy - 30, cx + 30, cy + 30], outline=hx(GOLD))
    t.img("record.bmp", im)
    cfg = f"""font: /.rockbox/fonts/{r18}
foreground color: {CREAM}
background color: {BG}
selector type: bar (gradient)
line selector start color: {SEL}
line selector end color: {BG}
line selector text color: {GOLD}
scrollbar: right
scrollbar width: 2"""
    sbs = f"""# Late Night: vinyl lounge
%wd
%Fl(2,{ital},128)
%Fl(3,{l14},96)
{vp(0,0,320,40,'-')}
%dr(0,0,-,-,{BG})
%dr(60,34,200,1,{GOLD})
{vp(48,6,224,26,2,CREAM,BG)}
%ac%s{TITLE}
{vp(262,10,52,16,3,MUTE,BG)}
%ar%bl%%
%Vi(-,16,44,296,-,1)"""
    wps = f"""# Late Night: Now Playing with a spinning record
%we
%Fl(4,{ital},128)
%Fl(5,{l16},128)
%Fl(6,{l14},96)
%xl(V,record.bmp,0,0,4)
%Cl(0,0,58,58,c,c)
{vp(13,54,136,136,'-')}
%?mp<%xd(Va)|%t(0.1)%xd(Va);%t(0.1)%xd(Vb);%t(0.1)%xd(Vc);%t(0.1)%xd(Vd)|%xd(Va)|%xd(Va)|%xd(Va)>
{vp(52,93,58,58,'-')}
%Cd
{vp(162,62,146,28,4,CREAM,BG)}
%s{T_TITLE}
{vp(162,94,146,20,5,GOLD,BG)}
%s{T_ARTIST}
{vp(162,116,146,18,6,MUTE,BG)}
%s{T_ALBUM}%?iy< · %iy|>
{vp(162,150,146,2,'-',GOLD,TRK)}
%pb(0,0,146,2,noborder)
{vp(162,158,70,16,6,MUTE,BG)}
%?mv<vol|%pc>
{vp(236,158,72,16,6,MUTE,BG)}
%ar%?mv<%pv dB|-%pr>
{vp(162,184,146,16,6,MUTE,BG)}
%?Fn<%snext · %?It<%It|%Fn>|side %pp of %pe>"""
    t.write(cfg, sbs, wps)

if __name__ == "__main__":
    for fn in (phosphor, broadsheet, nightdrive, side_a, blueprint, grid_theme, pixel_quest, late_night):
        fn()
        print("built", fn.__name__)
