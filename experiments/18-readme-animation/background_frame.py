"""替截圖加上和 README 其他圖片相同的外框，並輸出預覽。在 README圖 執行：make.py <docs/images>"""
import sys; d=sys.argv[1]; sys.argv=['x','raw','out']
exec(open('../../18-輸出/frame.py',encoding='utf-8').read().split("for l in ('en'")[0])
from PIL import Image
P=[]
for l in('en','zh-TW'):
    for m in('light','dark'):
        row=[]
        for n in('packager','background'):
            im=Image.open(f'raw/{n}-{l}-{m}.png'); im=im.crop((9,0,im.width-9,im.height-9))
            f=frame(im,m=='dark',1.25); f.save(f'{d}/{n if n=="packager" else "packager-background"}-{l}-{m}.png',optimize=True); row.append(f)
        im=Image.open(f'ui-{l}/'+('lake-night_600x420_21-dark-scope' if m=='dark' else 'lake_600x420_13-scope')+'.png')
        f=frame(im,m=='dark',1.5); f.save(f'{d}/background-{l}-{m}.png',optimize=True); row.append(f)
        P.append((m,row))
w=700; H=730; s=Image.new('RGB',(w*3,H*2))
for y,k in enumerate((2,1)):
    m,row=P[k]; s.paste((13,17,23) if m=='dark' else (255,)*3,(0,y*H,w*3,y*H+H))
    for x,f in enumerate(row): f=f.resize((w,round(w*f.height/f.width)),Image.LANCZOS); s.paste(f,(x*w,y*H+(H-f.height)//2),f)
s.save('sheet.png')
