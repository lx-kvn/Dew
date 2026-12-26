"""把 movie 的原始畫面加上圓角、陰影和游標，再輸出動畫。
用法：post.py <raw> <輸出名稱> <light|dark> <來源 fps> <輸出寬度> <每幾格取一格> <webp|gif|apng|sheet> [品質]"""
import sys, subprocess, numpy as np
from PIL import Image, ImageDraw, ImageFilter
raw, out, mode, fps, width, step, kind = sys.argv[1:8]
q = int(sys.argv[8]) if len(sys.argv) > 8 else 80
fps, width, step = int(fps), int(width), int(step)
W, H, M = 1200, 840, 72          # 2 倍的畫面，四周留給陰影的寬度
pts = [tuple(map(float, l.split())) for l in open(raw + '.txt')]
data = np.memmap(raw, np.uint8, 'r').reshape(-1, H, W, 4)

def rounded(size, box, r, ss=4):
    m = Image.new('L', (size[0]*ss, size[1]*ss), 0)
    ImageDraw.Draw(m).rounded_rectangle([v*ss for v in box], r*ss, fill=255)
    return m.resize(size, Image.LANCZOS)
CW, CH = W + 2*M, H + 2*M
mask = rounded((W, H), (0, 0, W-1, H-1), 16)
sh = rounded((CW, CH), (M, M+14, M+W-1, M+H+13), 16, 1).filter(ImageFilter.GaussianBlur(22))
sh = sh.point(lambda v: int(v * (0.5 if mode == 'dark' else 0.26)))
base = Image.new('RGBA', (CW, CH), (0, 0, 0, 0)); base.putalpha(sh)
edge = Image.new('RGBA', (CW, CH), (0, 0, 0, 0))
o = rounded((CW, CH), (M-2, M-2, M+W+1, M+H+1), 18)
line = Image.new('RGBA', (CW, CH), (255, 255, 255, 40) if mode == 'dark' else (0, 0, 0, 34))
base = Image.alpha_composite(base, Image.composite(line, edge, o))
# 游標：自己畫的箭頭，不使用系統的游標圖
A = [(0, 0), (0, 17), (4.1, 13.2), (6.9, 19.6), (9.6, 18.4), (6.9, 12.2), (12.3, 12.2)]
S = 2.3; ss = 4
cs = Image.new('RGBA', (48*ss, 64*ss)); d = ImageDraw.Draw(cs)
P = [((x*S+6)*ss, (y*S+6)*ss) for x, y in A]
d.polygon(P, fill=(255, 255, 255, 255)); d.line(P + P[:2], fill=(20, 20, 20, 255), width=int(2.6*ss), joint='curve')
cs = cs.resize((48, 64), Image.LANCZOS)
cshadow = Image.new('RGBA', (48, 64)); cshadow.putalpha(cs.getchannel('A').filter(ImageFilter.GaussianBlur(3)).point(lambda v: int(v*.35)))
def frame(i):
    a = data[i]
    im = Image.fromarray(a[:, :, [2, 1, 0]].copy(), 'RGB')
    f = base.copy(); f.paste(im, (M, M), mask)
    x, y = pts[i]; p = (int(round(x*2 + M - 6)), int(round(y*2 + M - 6)))
    f.alpha_composite(cshadow, (p[0], p[1]+3)); f.alpha_composite(cs, p)
    return f.resize((width, round(width*CH/CW)), Image.LANCZOS)
if kind == 'sheet':
    ts = [0.3, 1.1, 1.7, 2.1, 2.7, 3.0, 3.3, 4.0, 5.1, 5.4, 6.0, 7.9]
    fs = [frame(int(t*fps)) for t in ts]
    w, h = fs[0].size
    s = Image.new('RGB', (w*4, h*3), (13, 17, 23) if mode == 'dark' else (255, 255, 255))
    for n, f in enumerate(fs): s.paste(f, (n % 4*w, n//4*h), f)
    s.save(out)
else:
    w, h = width, round(width*CH/CW); r = fps//step
    a = {'webp': ['-c:v', 'libwebp_anim', '-quality', str(q), '-compression_level', '4', *(['-lossless', '1', '-pix_fmt', 'bgra'] if q == 100 else ['-pix_fmt', 'yuva420p']), '-loop', '0'],
         'apng': ['-c:v', 'apng', '-plays', '0'],
         'gif': ['-filter_complex', '[0]split[a][b];[a]palettegen=max_colors=255:stats_mode=diff[p];[b][p]paletteuse=dither=sierra2_4a:diff_mode=rectangle', '-loop', '0']}[kind]
    if kind == 'gif': bg = Image.new('RGBA', (w, h), (13, 17, 23, 255) if mode == 'dark' else (255, 255, 255, 255))
    p = subprocess.Popen(['ffmpeg', '-v', 'error', '-y', '-f', 'rawvideo', '-pix_fmt', 'rgba', '-s', f'{w}x{h}', '-r', str(r), '-i', '-', *a, '-f', kind, out], stdin=subprocess.PIPE)
    for i in range(0, len(pts), step):
        f = frame(i)
        if kind == 'gif': f = Image.alpha_composite(bg, f)
        p.stdin.write(f.tobytes())
    p.stdin.close(); sys.exit(p.wait())
