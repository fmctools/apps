#!/usr/bin/env python3
"""Draws the 5 emoji (20x20, 3 colours + clear, 2 bits a pixel) and prints the Rust tables for font.rs.
Run: python3 mkemoji.py > emoji.rs.txt   (also writes emoji_preview.png)"""
import math, sys
N=24; SS=6; K=1.2   # 24 x 24 dots; the shapes below are drawn on a 20 grid and scaled by K
def seg(px,py,a,b,c,d):
    vx,vy=c-a,d-b; L=vx*vx+vy*vy
    t=max(0,min(1,((px-a)*vx+(py-b)*vy)/L)) if L else 0
    return math.hypot(px-(a+t*vx),py-(b+t*vy))
def disc(px,py,cx,cy,r): return math.hypot(px-cx,py-cy)<=r
def arc(px,py,cx,cy,r,a0,a1,w):
    d=math.hypot(px-cx,py-cy)
    if abs(d-r)>w/2: return False
    a=math.degrees(math.atan2(py-cy,px-cx))%360
    return (a0%360)<=a<=(a1%360) if (a0%360)<=(a1%360) else (a>=(a0%360) or a<=(a1%360))
# each emoji: mask(px,py)->bool body, paint(px,py)->0 body colour(1) | 2 dark | 3 accent
def laugh():
    mask=lambda x,y: disc(x,y,10,10,9.4)
    def paint(x,y):
        if disc(x,y,3.3,11.8,1.7) or disc(x,y,16.7,11.8,1.7) or disc(x,y,3.9,14.6,1.1) or disc(x,y,16.1,14.6,1.1): return 3
        if seg(x,y,3.9,4.6,7.0,3.6)<.45 or seg(x,y,16.1,4.6,13.0,3.6)<.45: return 2
        if seg(x,y,4.6,6.4,7.6,7.9)<.8 or seg(x,y,7.6,7.9,4.6,9.4)<.8: return 2
        if seg(x,y,15.4,6.4,12.4,7.9)<.8 or seg(x,y,12.4,7.9,15.4,9.4)<.8: return 2
        if ((x-10)/5.6)**2+((y-11.4)/4.6)**2<=1 and y>10.6: return 2
        return 1
    return mask,paint
def smile():
    mask=lambda x,y: disc(x,y,10,10,9.4)
    def paint(x,y):
        if disc(x,y,4.4,12.2,1.6) or disc(x,y,15.6,12.2,1.6): return 3
        if arc(x,y,6.6,6.4,2.4,215,325,.55) or arc(x,y,13.4,6.4,2.4,215,325,.55): return 2
        if arc(x,y,7,9,2,180,360,1.0) or arc(x,y,13,9,2,180,360,1.0): return 2
        if arc(x,y,10,8.2,5.6,25,155,1.1): return 2
        return 1
    return mask,paint
def heart():
    def mask(px,py):
        x=(px-10)/7.5; y=(10.6-py)/7.5
        return (x*x+y*y-1)**3-x*x*y**3<=0
    def paint(x,y):
        if ((x-6.2)/1.9)**2+((y-6.0)/1.3)**2<=1 or disc(x,y,8.6,5.2,.55): return 3
        return 1
    return mask,paint
def thumb():
    def mask(x,y):
        body = 6<=x<=17 and 9.5<=y<=18 and not (x>15.5 and y<10.5)
        cap = seg(x,y,9.2,9.8,10.6,3.6)<=1.9
        cuff = 1.5<=x<=6.6 and 9.5<=y<=18.5
        return body or cap or cuff
    def paint(x,y):
        if arc(x,y,10.1,4.9,1.1,200,340,.55): return 2
        if x<5.0: return 3
        if 5.0<=x<=5.9 and y>9.2: return 2
        if x>9 and any(abs(y-v)<.45 for v in (12.4,14.7,17.0)) and x<15.8: return 2
        return 1
    return mask,paint
def pray():
    def un(x,y): return x-(19.5-y)*0.13-0.8   # lean the tips a little to the right; u = 10 is the middle line
    def mask(x,y):
        u=un(x,y)
        if y<1.5 or y>19.6: return False
        w=5.5*math.sin(math.pi*(y-1.5)/15.8)**.6 if y<=17.3 else 0
        return abs(u-10)<=w or (15.6<=y<=19.6 and abs(u-10)<=5.4)
    def paint(x,y):
        u=un(x,y)
        if y>16.2: return 3
        if 15.6<y<=16.2 and abs(u-10)<=5.4: return 2
        if abs(u-10)<.5 and 3.4<y<15.6: return 2
        if arc(u,y,7.9,12.6,2.3,110,320,.7): return 2
        if any(abs(y-t)<.35 for t in (5.4,)) and 1.0<abs(u-10)<3.0: return 2
        return 1
    return mask,paint
def build(mask0,paint0):
    mask=lambda x,y: mask0(x/K,y/K)
    paint=lambda x,y: paint0(x/K,y/K)
    px=[[0]*N for _ in range(N)]
    for r in range(N):
        for c in range(N):
            cnt={0:0,1:0,2:0,3:0}
            for i in range(SS):
                for j in range(SS):
                    x=c+(i+.5)/SS; y=r+(j+.5)/SS
                    if not mask(x,y): cnt[0]+=1; continue
                    # outline = body point with a non-body point within 1.05px
                    edge=any(not mask(x+1.05*K*math.cos(a*math.pi/4),y+1.05*K*math.sin(a*math.pi/4)) for a in range(8))
                    cnt[2 if edge else paint(x,y)]+=1
            body=SS*SS-cnt[0]
            if body*2<SS*SS: continue
            px[r][c]=max((1,2,3),key=lambda k:cnt[k])
    return px
def rgb565(h): r,g,b=int(h[1:3],16),int(h[3:5],16),int(h[5:7],16); return (r>>3)<<11|(g>>2)<<5|b>>3
E=[("1F602",laugh,("#FFCC33","#5A3300","#3AA0FF")),
   ("2764",heart,("#E8283C","#6A0F1C","#FF9AA8")),
   ("1F44D",thumb,("#FFCC33","#5A3300","#3A6FD8")),
   ("1F60A",smile,("#FFCC33","#5A3300","#FF8FA0")),
   ("1F64F",pray,("#FFCC33","#5A3300","#3A6FD8"))]
bits=bytearray(); pals=[]; imgs=[]
for cp,fn,pal in E:
    g=build(*fn()); imgs.append((g,pal))
    flat=[v for row in g for v in row]
    for i in range(0,len(flat),4):
        a,b,c,d=flat[i:i+4]; bits.append(a<<6|b<<4|c<<2|d)
    pals.append([rgb565(h) for h in pal])
sys.stdout.write("const EMOJI: [char; 5] = [%s];\n"%", ".join("'\\u{%s}'"%e[0] for e in E))
sys.stdout.write("const EMOJI_PAL: [[u16; 3]; 5] = [%s];\n"%", ".join("[%s]"%", ".join("0x%04X"%c for c in p) for p in pals))
sys.stdout.write("const EMOJI_BITS: [u8; %d] = [\n"%len(bits))
for i in range(0,len(bits),20): sys.stdout.write("    "+", ".join(str(b) for b in bits[i:i+20])+",\n")
sys.stdout.write("];\n")
from PIL import Image
S=10; im=Image.new("RGB",(N*S*5+60,N*S+20),(40,40,40))
for k,(g,pal) in enumerate(imgs):
    cols=[(40,40,40)]+[tuple(int(h[i:i+2],16) for i in (1,3,5)) for h in pal]
    for r in range(N):
        for c in range(N):
            im.paste(cols[g[r][c]],(10+k*(N*S+10)+c*S,10+r*S,10+k*(N*S+10)+c*S+S,10+r*S+S))
im.save("emoji_preview.png")
