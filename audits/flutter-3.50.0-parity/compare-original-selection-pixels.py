#!/usr/bin/env python3
"""Compare the original Flutter selection golden and mounted wgpu pixels."""
from functools import reduce
from pathlib import Path
from PIL import Image, ImageChops
import sys

root = Path(sys.argv[1])
style = sys.argv[2] if len(sys.argv) > 2 else 'width'
case = {'width': 'TextSelectionWidthStyle', 'height': 'TextSelectionStyle'}[style]
flutter = Image.open(root / f'test/widgets/editable_text_golden.{case}.1.png').convert('RGBA')
assert flutter.size == (2400, 1800)
raw = (root / 'incular_selection.rgba').read_bytes()
assert len(raw) == flutter.width * flutter.height * 4
incular = Image.frombytes('RGBA', flutter.size, raw)
incular.save(root / 'incular_selection.png')
editor = (0, 700, flutter.width, 1120)
for name, image in [('Flutter', flutter), ('Incular', incular)]:
    image = image.crop(editor)
    rgba = image.get_flattened_data()
    highlight = Image.new('L', image.size)
    def selected(r, g, b, a):
        if style == 'height':
            return a > 0 and b > r > g and b >= 80
        return r == g == 255 and b == 0 and a > 0
    highlight.putdata([255 if selected(*pixel) else 0 for pixel in rgba])
    b = highlight.getbbox()
    if b:
        b = (b[0], b[1] + editor[1], b[2], b[3] + editor[1])
    print(name, 'highlight bounds', b, 'editor pixels bbox', image.getbbox())
for name, (a, b) in [('full', (flutter, incular)), ('editor band', (flutter.crop(editor), incular.crop(editor)))]:
    delta = reduce(ImageChops.lighter, ImageChops.difference(a, b).split())
    counts = delta.histogram()
    print(name, 'exact=', counts[0], '/', a.width*a.height, 'off by >1=', sum(counts[2:]), 'max=', delta.getextrema()[1], 'bbox=', delta.getbbox())
