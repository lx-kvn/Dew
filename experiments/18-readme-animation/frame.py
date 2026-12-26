"""把截圖加上圓角和陰影。用法：frame.py <截圖資料夾> <輸出資料夾>"""
import sys, os
from PIL import Image, ImageDraw, ImageFilter
src, out = sys.argv[1:3]; os.makedirs(out, exist_ok=True)

def mask(size, box, r, ss=4):
    m = Image.new('L', (size[0]*ss, size[1]*ss)); ImageDraw.Draw(m).rounded_rectangle([v*ss for v in box], r*ss, fill=255)
    return m.resize(size, Image.LANCZOS)

def frame(im, dark, s):
    """s 是截圖的放大倍率。"""
    w, h = im.size; m = round(36*s); size = (w+2*m, h+2*m); r = round(8*s)
    sh = mask(size, (m, m+7*s, m+w-1, m+h-1+7*s), r, 1).filter(ImageFilter.GaussianBlur(11*s))
    f = Image.new('RGBA', size); f.putalpha(sh.point(lambda v: int(v*(0.5 if dark else 0.26))))
    edge = Image.composite(Image.new('RGBA', size, (255,255,255,40) if dark else (0,0,0,34)), Image.new('RGBA', size), mask(size, (m-1, m-1, m+w, m+h), r+1))
    f = Image.alpha_composite(f, edge); f.paste(im.convert('RGB'), (m, m), mask((w, h), (0, 0, w-1, h-1), r))
    return f

for l in ('en', 'zh-TW'):
    for d in ('light', 'dark'):
        im = Image.open(f'{src}/packager-{l}-{d}.png')
        # PrintWindow 的左、右、下各有 9 像素的隱形邊框（顯示比例 125%）
        im = im.crop((9, 0, im.width-9, im.height-9))
        frame(im, d == 'dark', 1.25).save(f'{out}/packager-{l}-{d}.png', optimize=True)
        im = Image.open(f'{src}/ui-{l}/10-uninstall-dragging{"-dark" if d == "dark" else ""}.png')
        frame(im, d == 'dark', 2).save(f'{out}/uninstall-{l}-{d}.png', optimize=True)
