import re,sys
from PIL import Image,ImageDraw,ImageFont
PX=22
font=ImageFont.truetype('NotoSansDevanagari-Medium.ttf',PX,layout_engine=ImageFont.Layout.BASIC)
chars=[chr(c) for c in range(0x915,0x93A) if c not in (0x929,0x931,0x934)]
chars+=list("अआइईउऊऋऍऑएऐओऔ")+list("ािीुूृॅेैॉोौ")+list("़्ँंः।॥")+[chr(c) for c in range(0x966,0x970)]
chars=sorted(set(chars),key=ord);print(len(chars))
rows=[];data=bytearray()
for ch in chars:
    adv=max(0,round(font.getlength(ch)))
    big=Image.new('L',(PX*3,PX*3),0);ImageDraw.Draw(big).text((PX,PX*2),ch,font=font,fill=255,anchor='ls')
    q=big.point(lambda v:(v*15+127)//255*17);box=q.getbbox()
    x0=y0=w=h=0;off=len(data)
    if box:
        x0,y0=box[0]-PX,box[1]-PX*2;w,h=box[2]-box[0],box[3]-box[1]
        px2=[min(3,((v//17)+2)//5) for v in q.crop(box).get_flattened_data()]
        px2.extend([0]*((-len(px2))%4))
        data.extend((px2[i]<<6)|(px2[i+1]<<4)|(px2[i+2]<<2)|px2[i+3] for i in range(0,len(px2),4))
    rows.append((ch,min(255,adv),x0,y0,w,h,off))
assert len(data)<65536 and all(-128<=r[2]<=127 and -128<=r[3]<=127 for r in rows)
print('bytes',len(data),'max h',max(r[5] for r in rows),'min y',min(r[3] for r in rows),'max y+h',max(r[3]+r[5] for r in rows))
gl="\n".join(f"        Glyph {{ c: '\\u{{{ord(ch):04X}}}', adv: {a}, x: {x}, y: {y}, w: {w}, h: {h}, off: {o} }}," for ch,a,x,y,w,h,o in rows)
bits="\n".join("        "+" ".join(f"{b}," for b in data[i:i+24]) for i in range(0,len(data),24))
hind=f"    hindi_glyphs: &[\n{gl}\n    ],\n    hindi_bits: &[\n{bits}\n    ],\n"
src=sys.argv[1];t=open(src).read()
# 1. drop T
a=t.index("/// NotoSans-SemiBold");b=t.index("/// NotoSans-Medium")
t=t[:a]+t[b:]
# 2. hindi tables at the end of B
end=t.rindex("};")
t=t[:end]+hind+t[end:]
open(sys.argv[2],'w').write(t)
