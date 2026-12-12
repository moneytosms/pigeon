"""Normalize optional fresh recaptures, not used for rebuilding included assets."""
from PIL import Image
from pathlib import Path
d=Path(__file__).parent/'assets'
for name,b in [('start',(218,244,1190,1118)),('verify',(221,130,1190,1228)), ('end',(233,465,1165,928))]:
 im=Image.open(d/(name+'.png'));assert im.width==1400;im.crop(b).save(d/(name+'.png'),optimize=True)
