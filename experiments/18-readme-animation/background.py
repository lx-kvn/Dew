"""畫 README 用的背景圖：晨霧中的山和湖面。淺色和夜晚各一張，完全由程式產生。"""
import numpy as np, sys
from PIL import Image
W,H=2000,1400; S=2; w,h=W*S,H*S
x=np.linspace(0,1,w); y=np.linspace(0,1,h)[:,None]
def ridge(seed,base,amp,rough):
    r=np.random.default_rng(seed); v=np.zeros(w)
    for o in range(1,9):
        n=2**o; v+=np.interp(x*n,np.arange(n+2),r.uniform(-1,1,n+2)) *rough**o if o>4 else np.interp((1-np.cos(np.pi*((x*n)%1)))/2+np.floor(x*n),np.arange(n+2),r.uniform(-1,1,n+2))*rough**o
    return base+amp*v
def mix(a,b,t): return a+(b-a)*t[...,None]
def draw(out,sky,far,near,haze,glow):
    top,bot=[np.array(c,float) for c in sky]; far,near,haze,glow=[np.array(c,float) for c in(far,near,haze,glow)]
    im=mix(np.broadcast_to(top,(h,w,3)),bot,np.broadcast_to(np.clip(y/.62,0,1)**1.2,(h,w)))
    d=np.exp(-(((x-.70)/.34)**2+((y-.44)/.30)**2)); im=mix(im,glow,d*.55)
    L=.72                                   # 湖面的高度
    n=6
    for i in range(n):
        t=i/(n-1); r=ridge(11+i*7,.36+.27*t,.13-.05*t,.50)
        c=mix(np.broadcast_to(far,(h,w,3)),near,np.full((h,w),t**1.15))
        fog=np.clip((y-r)/(.24-.08*t),0,1)**1.4*(.85-.45*t); c=mix(c,haze,fog)
        a=np.clip((y-r)*h/1.5+.5,0,1); im=mix(im,c,a)
    k=int(L*h); m=h-k                       # 倒影：上下翻轉、往下漸暗，水平方向模糊
    ref=im[k-m:k][::-1].copy(); ys=np.linspace(0,1,m)[:,None]
    img=Image.fromarray(ref.clip(0,255).astype('uint8')).resize((w//24,m//4),Image.BOX).resize((w,m),Image.BICUBIC)
    ref=ref*.35+np.asarray(img,float)*.65
    ref=mix(ref,near*.9+haze*.1,np.broadcast_to(.12+.45*ys,(m,w)))
    im[k:]=ref
    im=mix(im,haze,np.broadcast_to(np.exp(-((y-L)/.035)**2)*.38,(h,w)))
    im+=np.random.default_rng(1).normal(0,1.2,(h,w,1))
    Image.fromarray(im.clip(0,255).astype('uint8')).resize((W,H),Image.LANCZOS).save(out,quality=93)
o=sys.argv[1]
draw(o+'/lake.jpg',((150,184,190),(226,230,214)),(150,180,178),(28,74,70),(222,230,220),(250,240,214))
draw(o+'/lake-night.jpg',((10,20,30),(44,70,80)),(44,70,78),(6,20,24),(66,96,102),(120,146,146))
