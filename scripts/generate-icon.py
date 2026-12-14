"""Generate the original komugi wheat icon. Requires Pillow only."""
from pathlib import Path
from PIL import Image, ImageDraw
import math
out = Path(__file__).resolve().parents[1] / "assets"
out.mkdir(exist_ok=True)
im = Image.new("RGBA", (512,512), (0,0,0,0))
d = ImageDraw.Draw(im)
d.rounded_rectangle((5,5,507,507),radius=110, fill="#234d43")
d.rounded_rectangle((18,18,494,494),radius=99, outline="#406e5b",width=5)
d.line([(179,419),(274,135)],fill="#f5d47c",width=13)
# Symmetrical grain pairs with a diagonal stalk.
def leaf(cx,cy,angle):
    pts=[]
    for i in range(80):
        t=math.pi*2*i/80
        a,b=39*math.cos(t),17*math.sin(t)
        pts.append((cx+a*math.cos(angle)-b*math.sin(angle),cy+a*math.sin(angle)+b*math.cos(angle)))
    d.polygon(pts,fill="#efca72")
for j in range(4):
    y=327-j*48
    x=210+j*16
    leaf(x-27,y-17,-2.12)
    leaf(x+30,y-2,-.43)
leaf(280,104,-1.22)
# Small terminal prompt, so the icon remains recognisable at 16 px.
d.line([(328,342),(351,360),(328,379)],fill="#e3eee7",width=10)
d.line([(367,379),(399,379)],fill="#e3eee7",width=10)
im.resize((256,256),Image.Resampling.LANCZOS).save(out/"komugi.png")
im.save(out/"komugi.ico",sizes=[(16,16),(24,24),(32,32),(48,48),(64,64),(128,128),(256,256)])
