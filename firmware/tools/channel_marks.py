"""Original five channel markers. Pillow 13, no fonts or external images."""
from pathlib import Path
from PIL import Image,ImageDraw
def build():
    root=Path(__file__).resolve().parents[2]/'assets/icons'
    for i,colors in enumerate([('#3066FA','#18A4EF'),('#7551E4','#B38BFF'),('#E76345','#FFAD56'),('#188991','#24D8AF'),('#D53973','#FB7798')]):
        base=Image.new('RGBA',(512,512))
        d=ImageDraw.Draw(base)
        def rgb(h):return bytes.fromhex(h[1:])
        for y in range(512):
            d.line((0,y,511,y),fill=tuple(round(a+(b-a)*y/511) for a,b in zip(*map(rgb,colors))))
        mask=Image.new('L',base.size);ImageDraw.Draw(mask).rounded_rectangle((0,0,511,511),122,fill=255)
        base.putalpha(mask)
        def line(*p):
            d.line(p,fill='white',width=39,joint='curve')
            for x,y in p:d.ellipse((x-19,y-19,x+19,y+19),fill='white')
        if i==0:
            line((177,164),(88,256),(177,348));line((335,164),(424,256),(335,348));line((284,125),(228,387))
        elif i==1:
            for j in range(3):
                x=103+j*95;line((x,157),(x+108,256),(x,355))
        elif i==2:
            d.rounded_rectangle((91,116,421,361),87,outline='white',width=38)
            line((171,343),(171,409),(254,350));line((192,240),(193,240));line((263,240),(330,240))
        elif i==3:
            line((122,119),(122,391));line((374,117),(215,257),(375,392));line((352,256),(390,256))
        else:
            line((78,157),(160,359),(256,206),(352,359),(434,157));line((255,118),(257,118))
        base.resize((256,256),Image.Resampling.LANCZOS).save(root/f'{i}.png')
        if i==0:base.save(root/'codex-light.ico',sizes=[(x,x) for x in (16,32,48,64,128,256)])
if __name__=='__main__':build()
