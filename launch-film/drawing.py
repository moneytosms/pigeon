"""Ink, world projection and Pigeon's animated carrier. All artwork in 1920 x 1080 units."""
import os,ctypes,glob,functools,json,random
from math import *
import cairo,numpy as np
from pathlib import Path
ROOT=Path(__file__).resolve().parent
fc=ctypes.CDLL('libfontconfig.so.1')
for f in (ROOT/'fonts').glob('*.ttf'):
 assert fc.FcConfigAppFontAddFile(None,os.fsencode(f))
I='#1C2548'; B='#535ACF'; L='#C9D5FF'; M='#98DDC2'; P='#FFFAEC'; R='#EA5436'; A='#FFB752'; D='#111932'; F='#F6F5FE'; W='#FFFFFF'; G='#266655'; H='#2A355E'; Z='#21242D'
TAU=pi*2
def sat(x):return max(0,min(1,x))
def sm(x):x=sat(x);return x*x*(3-2*x)
def e(t,a=0,d=.5):return sm((t-a)/d)
def out(t,a=0,d=.5):return 1-(1-sat((t-a)/d))**4
def bounce(t,a=0,d=.54):
 u=sat((t-a)/d)-1;return 1+2.6*u**3+1.6*u*u
def mix(a,b,t):return a+(b-a)*t
def init(ctx):
 global c;c=ctx;c.set_line_cap(cairo.LINE_CAP_ROUND);c.set_line_join(cairo.LINE_JOIN_ROUND)
@functools.lru_cache(None)
def channels(h):return tuple(int(h[i:i+2],16)/255 for i in (1,3,5))
def ink(color,alpha=1):c.set_source_rgba(*channels(color),sat(alpha))
def group(x=0,y=0,r=0,k=1,sy=None):
 c.save();c.translate(x,y);c.rotate(r);c.scale(max(.0001,k),max(.0001,k if sy is None else sy))
def done():c.restore()
def fill(col,width=0,a=1):
 ink(col,a)
 if width: c.set_line_width(width);c.stroke()
 else:c.fill()
def bg(col):ink(col);c.paint()
def dot(x,y,r,col=I,w=0,a=1):
 if r<.01:return
 c.new_sub_path();c.arc(x,y,r,0,TAU);fill(col,w,a)
def rr(x,y,w,h,r=20):
 r=min(w/2,h/2,r);c.new_sub_path()
 for j,(xx,yy) in enumerate([(x+w-r,y+r),(x+w-r,y+h-r),(x+r,y+h-r),(x+r,y+r)]):
  c.arc(xx,yy,r,(j-1)*pi/2,j*pi/2)
 c.close_path()
def box(x,y,w,h,r,col,stroke=0,a=1):
 if w<.001 or h<.001:return
 rr(x,y,w,h,r);fill(col,stroke,a)
def poly(pts,col,w=0,a=1,close=False):
 if len(pts)<2:return
 c.move_to(*pts[0])
 for pt in pts[1:]:c.line_to(*pt)
 if close:c.close_path()
 fill(col,w,a)
def line(x,y,xx,yy,col=I,w=5,a=1):poly([(x,y),(xx,yy)],col,w,a)
def bez(points,col,w=4,a=1):
 c.move_to(*points[0]);c.curve_to(*points[1],*points[2],*points[3]);fill(col,w,a)
def stroke(x,y,xx,yy,col=I,w=5,q=1,a=1):
 if q<.005:return
 dx=(xx-x)*q;dy=(yy-y)*q
 bez([(x,y),(x+dx*.31,y+dy*.31-2.2),(x+dx*.66,y+dy*.66+1.8),(x+dx,y+dy)],col,w,a)
def star(x,y,r,col,a=1):
 poly([(x+cos(j*pi/4)*r*(.26 if j%2 else 1),y+sin(j*pi/4)*r*(.26 if j%2 else 1)) for j in range(8)],col,0,a)
def rays(x,y,r,t,col=R,n=9):
 q=out(t,0,.58)
 for i in range(n):
  a=i*TAU/n-.3;d=r*(.5+q*.9);l=r*(.21+.21*sin(i*38))*(1-e(t,.25,.35))
  if l>0:line(x+d*cos(a),y+d*sin(a),x+(d+l)*cos(a),y+(d+l)*sin(a),col,6,1-e(t,.4,.22))
def check(x,y,k,t,col=G):
 q=e(t,0,.19);v=e(t,.16,.25)
 line(x-23*k,y-2*k,x+(-23+16*q)*k,y+(-2+16*q)*k,col,7*k,q)
 line(x-7*k,y+14*k,x+(-7+33*v)*k,y+(14-34*v)*k,col,7*k,v)
def text(s,x,y,size,col=I,font='b',align='l',maxw=None,a=1):
 if not s or size<=0 or a<=0:return 0
 name={'m':'DM Mono','h':'Caveat','b':'DM Sans','r':'DM Sans'}[font]
 c.select_font_face(name,cairo.FONT_SLANT_NORMAL,cairo.FONT_WEIGHT_BOLD if font in ('h','b') else cairo.FONT_WEIGHT_NORMAL)
 c.set_font_size(size);ext=c.text_extents(s)
 if maxw and ext.width>maxw:c.set_font_size(size*maxw/ext.width);ext=c.text_extents(s)
 xx=x-ext.x_bearing-ext.width*{'l':0,'c':.5,'r':1}[align]
 ink(col,a);c.move_to(xx,y);c.show_text(s)
 return ext.x_advance
def title(s,x,y,size,t,col=I,maxw=850,font='b',align='l',delay=0):
 q=out(t,delay,.72)
 if q==0:return
 group(x,y);c.rectangle(-2050,-size*1.14,4100,size*1.44);c.clip();text(s,0,(1-q)*size*1.33,size,col,font,align,maxw);done()
def note(s,x,y,t,size=62,col=B,r=-.07,mw=880):
 q=bounce(t,0,.45);group(x,y+18*(1-q),r,q);text(s,0,0,size,col,'h','l',mw);done()
def paper(t,col=P,grid=True):
 bg(col);dark=col in [I,D,B,H]
 if grid:
  dust=L if dark else B
  for yy in range(-1,25):
   for xx in range(-1,42):
    c.new_sub_path();c.arc(xx*48+(t*4)%48,yy*48+(t*2)%48,1.65,0,TAU)
  fill(dust,0,.19 if dark else .16)
def border(t,meta='PIGEON     /     0.9',dark=False):
 col=L if dark else I
 for x,y,dx,dy in [(45,45,1,1),(1875,45,-1,1),(1875,1035,-1,-1),(45,1035,1,-1)]:
  line(x,y,x+dx*26,y,col,2,.55);line(x,y,x,y+dy*26,col,2,.55)
 text(meta,90,76,23,col,'m')
def route(pts,q,col=I,w=4,dashes=False,alpha=1):
 if q<=0:return pts[0]
 n=len(pts)-1;m=int(n*sat(q));p=pts[:m+1]
 if m<n:
  f=n*q-m;p=p+[(mix(pts[m][0],pts[m+1][0],f),mix(pts[m][1],pts[m+1][1],f))]
 if dashes:c.set_dash([w*2.2,w*2.4])
 poly(p,col,w,alpha);c.set_dash([])
 return p[-1]
def arcpts(p1,p2,h=95,n=100,sway=0):
 return [(mix(p1[0],p2[0],i/n)+sway*sin(i/n*pi),mix(p1[1],p2[1],i/n)-h*4*(i/n)*(1-i/n)) for i in range(n+1)]
def mail(x,y,k=1,r=0,col=P,outline=I,seal=True):
 group(x,y,r,k);box(-74,-46,148,92,11,col);box(-74,-46,148,92,11,outline,5)
 poly([(-70,-40),(0,6),(70,-40)],outline,5)
 line(-68,40,-22,-5,outline,3);line(68,40,22,-5,outline,3)
 if seal:dot(0,5,13,R);dot(0,5,13,outline,3)
 done()
def pointer(x,y,t=0,col=I):
 group(x,y,-.19,1-.18*sin(pi*e(t,0,.27)))
 p=[(0,0),(5,55),(19,42),(32,66),(44,60),(30,36),(49,34)]
 poly(p,col);poly(p,P,4,1,True);done()
 if t>=0:rays(x,y,35,t,R,7)
def carrier(x,y,k,t,r=0,flap=1):
 """Redrawn from Pigeon's 128-unit SVG; extended wings for in-flight shots."""
 group(x,y,r,k);c.translate(-64,-65)
 for s in [-1,1]:
  c.save();c.translate(64+s*37,80);c.scale(s,1);c.rotate(-.45+flap*.48*sin(t*11))
  c.move_to(-9,-6);c.curve_to(12,-13,29,-9,54,-27);c.curve_to(57,-19,54,-11,46,-5);c.curve_to(60,-7,43,11,34,11);c.curve_to(34,17,24,25,6,23);c.line_to(-8,20);c.close_path();c.set_source_rgb(*channels('#929FE5'));c.fill_preserve();fill(I,4)
  bez([(14,4),(23,5),(34,1),(44,-4)],I,2.3);c.restore()
 box(14,63,100,51,26,I);box(24,61,80,43,18,'#58CEBB')
 group(64,55,.045*sin(t*4));c.translate(-64,-55)
 c.move_to(20,54);c.curve_to(20,36,32,23,50,19);c.line_to(42,13);c.curve_to(52,10,60,12,66,16);c.curve_to(71,10,75,10,81,11);c.line_to(77,19);c.curve_to(96,22,108,36,108,54);c.curve_to(108,70,92,80,64,80);c.curve_to(36,80,20,70,20,54);c.close_path();ink('#C2CFF3');c.fill_preserve();fill(I,5)
 c.move_to(28,56);c.curve_to(32,38,39,40,47,41);c.curve_to(59,44,69,44,81,41);c.curve_to(96,38,99,47,100,56);c.curve_to(104,70,82,77,64,77);c.curve_to(46,77,24,70,28,56);fill('#F8FAFF')
 poly([(53,59),(64,51),(75,59),(64,71)],A);poly([(53,59),(64,51),(75,59),(64,71)],I,3.5,1,True)
 for xx in [41,87]:
  b=1-.9*max(0,1-abs(t%3.1-1.7)/.1);group(xx,51,0,1,b*1.2);dot(0,0,7,I);dot(2,-2.6,2,W);done()
 done()
 group(64,101+sin(t*6)*1.5);box(-33,-14,66,29,6,P);box(-33,-14,66,29,6,I,5);poly([(-30,-11),(0,4),(30,-11)],I,4);done()
 for s in [-1,1]:
  group(64+s*37,93,-s*.35,.85,1.15);dot(0,0,13,'#929FE5');dot(0,0,13,I,4);done()
 done()
@functools.lru_cache(None)
def picture(file):return cairo.ImageSurface.create_from_png(str(ROOT/'assets'/(file+'.png')))
def grab(file,x,y,width,r=0,shadow=True):
 img=picture(file);k=width/img.get_width();h=k*img.get_height()
 group(x,y,r);w=width
 if shadow:box(-w*.5+14,-h*.5+18,w,h,27,I,0,.25)
 rr(-w*.5,-h*.5,w,h,25);c.clip();c.scale(k,k);c.set_source_surface(img,-img.get_width()/2,-img.get_height()/2);c.get_source().set_filter(cairo.FILTER_BILINEAR);c.paint();done()
def world_data():
 land=json.loads((ROOT/'assets'/'land.json').read_text());pts=[];ends=[0]
 for f in land['features']:
  for poly in f['geometry']['coordinates']:
   pts.extend(poly);ends.append(len(pts))
 a=np.radians(np.array(pts));return np.stack((np.cos(a[:,1])*np.sin(a[:,0]),np.sin(a[:,1]),np.cos(a[:,1])*np.cos(a[:,0])),1),ends
V,ENDS=world_data()
def globe(x,y,r,lon,t,dark=True,connections=True):
 """Orthographic projection of Natural Earth shorelines. Glowing paths are illustrative."""
 group(x,y,-.165)
 ocean=H if dark else '#E7EAFF'; coast=M if dark else B; col=P if dark else I; ice=L if dark else B
 dot(0,0,r,ocean);c.save();c.arc(0,0,r,0,TAU);c.clip()
 # Globe graticule
 for i in range(-3,4):
  a=i*18*pi/180;u=r*cos(a);v=-r*sin(a);line(-u,v,u,v,ice,max(1,r*.003),.33)
 for i in range(-5,6):
  z=sin(i*pi/11+lon%(.285599)); poly([(r*z*cos(j*pi/60),r*sin(j*pi/60)) for j in range(-30,31)],ice,max(1,r*.003),.25)
 pts=V@np.array([[cos(lon),0,sin(lon)],[0,-1,0],[-sin(lon),0,cos(lon)]])
 # Clip land to the horizon, mapping the back arc to the rim.
 X=pts[:,0];Y=pts[:,1];Zs=pts[:,2]
 d=np.where(Zs<0,1.005/np.maximum(np.hypot(X,Y),.00001),1)*r
 X=X*d;Y=Y*d
 for a,b in zip(ENDS,ENDS[1:]):
  if Zs[a:b].max()<=0:continue
  if b-a>40 and (X[a:b-1]*Y[a+1:b]-X[a+1:b]*Y[a:b-1]).sum() < -r*r:
   c.new_sub_path();c.arc(0,0,r*1.01,0,TAU);c.close_path()
  c.move_to(X[a],Y[a])
  for j in range(a+1,b):
   if Zs[j]<0 and Zs[j-1]<0 and abs(X[j]-X[j-1])+abs(Y[j]-Y[j-1])>r*.08:
    aa=atan2(Y[j-1],X[j-1]);bb=atan2(Y[j],X[j]);delta=(bb-aa+pi)%TAU-pi
    for n in range(1,1+int(abs(delta)*26)):
     th=aa+delta*n/(1+int(abs(delta)*26));c.line_to(r*1.006*cos(th),r*1.006*sin(th))
   c.line_to(X[j],Y[j])
  c.close_path()
 fill(coast,0,.96)
 for j in range(11):
  w=.065*r;line(-r+j*w*.88,.7*r,-.6*r+j*w*.88,r,ice,2,.24)
 c.restore();dot(0,0,r,col,4,.94);dot(-2,3,r+6,ice,1.8,.6)
 if connections:
  anchors=[(-.62,-.29),(.22,-.63),(.68,-.21),(.51,.42),(-.19,.47),(-.13,-.14),(-.70,.12)]
  for i,(a,b) in enumerate([(0,1),(1,2),(2,3),(0,5),(5,3),(4,2),(6,1),(6,4),(4,3),(5,1)]):
   q=out(t,i*.26,.9)
   if q<=0:continue
   p1=tuple(j*r for j in anchors[a]);p2=tuple(j*r for j in anchors[b]);arr=arcpts(p1,p2,(.13+i%3*.09)*r,48)
   route(arr,q,col,3,False,.72)
   for pt in [p1,p2]:dot(*pt,7*q,R);dot(*pt,10*q,col,2)
   v=(t*.38+.117*i)%1;xx,yy=arr[int(v*q*48)];dot(xx,yy,7,A);dot(xx,yy,15,A,0,.19)
 done()
