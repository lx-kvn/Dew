"""把兩種圖示的安裝畫面加上和 frame.py 相同的圓角與陰影。在 18-輸出 執行。"""
import sys
from PIL import Image
sys.argv = ['', '', '圓角']
g = {}; exec(open('frame.py', encoding='utf8').read().split("for l in ('en'")[0], g)
s = Image.new('RGB', (1800, 1320), 'white')
for L in ('en', 'zh-TW'):
    for m in ('light', 'dark'):
        for x, v in enumerate(('original', 'rounded')):
            im = Image.open(f'圓角/ui-{L}-{v}/01-install{"-dark" if m == "dark" else ""}.png')
            f = g['frame'](im, m == 'dark', 2); f = f.resize((900, round(900*f.height/f.width)), Image.LANCZOS)
            f.save(f'圓角/icon-{v}-{L}-{m}.png', optimize=True)
            if (L, m) in (('zh-TW', 'light'), ('en', 'dark')):
                y = 660*(m == 'dark'); s.paste((13, 17, 23) if m == 'dark' else (255,)*3, (x*900, y, x*900+900, y+660)); s.paste(f, (x*900, y), f)
s.save('圓角/sheet.png')
i = Image.open('圓角/rounded.png'); print('圓角圖示', i.size, i.convert('RGBA').getbbox())
