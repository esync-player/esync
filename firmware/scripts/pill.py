#!/usr/bin/env python3
"""Emit Rockbox %dr() lines that draw a rounded rectangle (pill) row by row.
usage: pill.py x y w h radius color"""
import math, sys
x, y, w, h, r = map(int, sys.argv[1:6]); col = sys.argv[6]
out = []
for i in range(r):
    d = r - i - 0.5
    inset = int(round(r - math.sqrt(max(r * r - d * d, 0))))
    out.append(f"%dr({x+inset},{y+i},{w-2*inset},1,{col})")
    out.append(f"%dr({x+inset},{y+h-1-i},{w-2*inset},1,{col})")
out.append(f"%dr({x},{y+r},{w},{h-2*r},{col})")
print("".join(out))
