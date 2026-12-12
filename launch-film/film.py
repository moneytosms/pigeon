"""Pigeon / One quick question. Timeline seconds, vector motion at native 1080p."""
import drawing as d
from drawing import *
def sky(t,col=D):
 bg(col)
 for i in range(102):
  x=(i*2387+t*(6+i%7))%1920;y=(i*i*713+131*i+89-t*3)%1080
  if i%8==0:star(x,y,6+3*sin(i+t*1.8),L,.8)
  else:dot(x,y,1.35+i%3,L,0,.35+.25*sin(i+t*1.6))
def seal(x,y,r,txt,t,col=R,angle=-.12):
 q=bounce(t,0,.29)
 if q<=0:return
 group(x,y,angle,.1+.9*q)
 dot(0,0,r,P);dot(0,0,r,col,6);dot(0,0,r-13,col,2)
 for i in range(36):
  a=i*TAU/36;line((r-25)*cos(a),(r-25)*sin(a),(r-18)*cos(a),(r-18)*sin(a),col,2)
 box(-r-8,-34,r*2+16,68,6,P);box(-r-8,-34,r*2+16,68,6,col,5)
 text(txt,0,16,r*.48,col,'b','c',r*1.83)
 star(0,-r*.54,13,col);star(0,r*.54,13,col)
 done()
def wipe(t,a,col,orient=1):
 q=e(t,a,.53)
 if q<=0:return
 group(mix(-340,2280,q) if orient==1 else 1920-mix(-340,2280,q),540,-.17*orient)
 if orient==1:
  box(-3200,-1240,3200,2480,0,col);line(9,-1240,9,1240,I,9)
 else:box(0,-1240,3200,2480,0,col);line(-9,-1240,-9,1240,I,9)
 done()
def disc(t,a,x,y,col):
 q=e(t,a,.62)
 if q:dot(x,y,2500*q,col)
def smalllabel(t,x,y,s,light=False):
 col=L if light else I;text(s,x,y,25,col,'m','l',900,out(t,0,.5))
def scribble(x,y,ww,col,t):
 route([(x+ww*j/80,y+sin(j*.072)*5+2*sin(.13*j)) for j in range(81)],out(t,0,.59),col,7)
 route([(x+ww*(1-j/76),y+6+j*.23) for j in range(48)],out(t,.31,.3),col,3)
def opening(t):
 sky(t)
 # Glassy FOCUS rings of an editorial countdown.
 for i in range(3):
  r=380+i*175+35*sin(.8*t)
  dot(960,540,r,L,1.8,.19)
  a=t*.35+i*2.2;dot(960+r*cos(a),540+r*sin(a),5,A)
 for i in range(60):
  r=435;th=i*TAU/60+t*.05;ll=16 if i%5==0 else 7
  line(960+r*cos(th),540+r*sin(th),960+(r+ll)*cos(th),540+(r+ll)*sin(th),L,3,.35)
 q=e(t,1.8,.62);group(960,540-287*q,0,mix(1,.59,q))
 text('JUST BEFORE RELEASE',0,-128,32,M,'m','c',820)
 text('23:57:'+str(int(t)).zfill(2),0,96,207,P,'m','c',1260)
 done()
 q=out(t,.54,.68)
 group(960,821-q*65-128*e(t,1.8,.6),-.039,bounce(t,.48,.48))
 box(-493,-72,996,154,29,B);box(-506,-86,1000,155,29,P);box(-506,-86,1000,155,29,I,6)
 text('Can I merge the login fix?',0,17,68,I,'b','c',932)
 done()
 for i,(xx,yy,s,c1,r) in enumerate([(330,328,'Schedule a call?',M,-.18),(1570,350,'Start a server?',A,.13),(389,833,'Another account?',L,.076),(1487,782,'Make a workspace?',P,-.082)]):
  dt=t-2.15-i*.34
  if dt<=0:continue
  q=bounce(dt);group(xx,yy+(1-q)*470+7*sin(t*4+i),r,q)
  box(-287,-74,574,148,14,I);box(-294,-85,574,148,14,c1);box(-294,-85,574,148,14,I,6);text(s,-5,10,55,I,'h','c',540)
  stroke(-270,1,260,-20,R,10,out(t,3.62+i*.1,.18));done()
 if t>3.99:note('It’s one question.',686,982,t-4,70,M,-.06)
 disc(t,4.62,964,526,P)
def reveal(t):
 paper(t);q=out(t,0,1.2)
 x=1429+300*(1-q);y=514+34*sin(t*.55);r=392+39*sin(.68*t)
 globe(x,y,r,.6+t*.19,t,False)
 for j in range(4):
  px=x+r*1.12*cos(.5*t+j*1.57);py=y+r*.92*sin(.5*t+j*1.57);star(px,py,12+j*4,R if j%2 else B)
 border(t,'FIELD NOTES    /    01                         PIGEON  0.9')
 title('Pigeon',128,478,241,t,I,836)
 scribble(150,519,683,R,t-.35)
 title('A room for',143,690,99,t-.54,I,780)
 title('right now.',143,808,109,t-.8,B,820)
 note('No account needed.',158,936,t-2,65,G,-.04)
 z=sat(t/6.6);px=mix(845,2066,z);py=580+310*sin(pi*z)-150*z
 trail=[(mix(845,2066,i/130),580+310*sin(pi*i/130)-150*i/130) for i in range(131)]
 route(trail,z,I,4,True);carrier(px,py,1.4+.42*sin(t*.45),t,.19*cos(z*pi))
 smalllabel(t,1165,1012,'ILLUSTRATED ROUTES')
 wipe(t,6.47,L)
def host(t):
 paper(t,L);border(t,'01     /     HOST                                     BROWSER RELAY PREVIEW')
 x=126+65*(1-out(t))
 title('It starts',x,335,125,t,I,755);title('in your tab.',x,474,123,t-.22,B,770)
 note('You’re the host.',144,604,t-.68,75,I,-.065)
 title('Send a one-use invite privately.',136,752,46,t-1.45,I,757,'r')
 title('Keep the tab open.',136,820,46,t-1.65,I,738,'r')
 smalllabel(t,130,982,'LOCAL CAPTURE   /   RELAY CONFIGURED')
 q=out(t,.05,.68);x=1385+840*(1-q);y=551+8*sin(t)
 grab('start',x,y,898)
 if t>1.8:
  f=e(t,1.89,1.15);px=mix(1710,1135,f)+29*sin(f*pi);py=mix(426,829,f)-116*sin(pi*f)
  pointer(px,py,t-3.11)
 if t>3.12:
  p=e(t,3.12,1.6)
  pts=arcpts((1155,836),(265,260),342,90);x,y=route(pts,p,I,4,True)
  mail(x,y,bounce(t,3.08,.36)*1.1,.25-.72*p)
 wipe(t,4.47,P,-1)
def verify(t):
 paper(t);border(t,'02     /     APPROVAL                                          PINS HIDDEN')
 dx=439+23*e(t,1.3,3);grab('verify',dx-1055*(1-out(t,0,.69)),554,774)
 title('An invite',962,288,120,t-.13,I,819)
 title('isn’t a yes.',962,425,127,t-.34,B,845)
 title('Check both full pins on a call.',966,572,49,t-.92,I,814,'r')
 title('Then approve your guest.',966,641,49,t-1.25,I,802,'r')
 for i in range(2):
  u=t-1-i*.8
  if u>0:
   yy=572+i*236;xx=dx-284
   for j in range(12):dot(xx+j*37+8,yy,7,I,0,e(u,j*.05,.1))
   check(xx+547,yy,.95,u-.5,G)
 v=e(t,2.4,.91)
 if t>2.4:pointer(mix(890,430,v),mix(624,904,v),t-3.35)
 if t>3.41:
  seal(1366,838,134,'APPROVED',t-3.41,G,-.15)
  rays(1366,838,153,t-3.41,G,17)
 wipe(t,5.47,D)
def symnode(x,y,r,col,t,host=False):
 dot(x,y,r+13,col,2,.5);dot(x,y,r,I);dot(x,y,r,col,5)
 if host:carrier(x,y,1.02*r/83,t,0,.24)
 else:
  dot(x,y-19*r/62,19*r/62,col);box(x-35*r/62,y+7*r/62,70*r/62,36*r/62,17*r/62,col)
def relay(t):
 sky(t)
 globe(1494,578,615,1.4+t*.21,t,True,False)
 # Mask globe for foreground network labels.
 group();ink(D,.45);d.c.paint();done()
 border(t,'03     /     INSIDE THE RELAY    /    ILLUSTRATION',True)
 title('Your tab hosts.',111,284,115,t,P,1100);title('The relay carries.',111,424,115,t-.23,P,1170)
 title('Encrypted messages.',120,539,53,t-.65,P,826,'r')
 title('No personal server.',120,606,53,t-1,P,826,'r')
 text('The relay can see connection details and timing.',121,980,32,L,'r','l',1120,e(t,1.4,.65))
 hx,hy=320,782;rx,ry=953,754;syms=[(1635,329),(1755,624),(1544,892)]
 q=out(t,.32,.4);symnode(hx,hy,83*q,M,t,True) if q>.01 else None
 if t>.72:
  for i,(x,y) in enumerate([(hx,hy)]+syms):
   f=t-.78-i*.27
   if f<0:continue
   arr=arcpts((x,y),(rx,ry),78 if i!=1 else -17)
   route(arr,out(f,0,.7),P,4,True,.75)
   if i>0:symnode(x,y,62*bounce(f),P,t)
   for j in range(2):
    u=(f*.33+j*.5)%1;x1,y1=arr[int(u*100)]
    if f>.7:mail(x1,y1,.43 if i else .56,.11*sin(t*4+i),A if i==0 else M)
  group(rx,ry,0,bounce(t,.73,.44));box(-110,-65,220,130,29,B);box(-110,-65,220,130,29,P,4)
  text('RELAY',0,14,42,P,'m','c');done()
  text('HOST',hx,917,30,M,'m','c')
  text('GUESTS',1628,211,30,P,'m','c')
 disc(t,6.4,958,753,L)
def desk(t):
 paper(t,L);border(t,'04     /     THE HANDOFF                                    LOCAL BROWSER CAPTURE')
 # The real capture is panned across its log, with each actual row revealed in order.
 q=out(t,0,.61);w=1360;left=93-(1-q)*1530;top=131;s=w/1400
 group(left,top);box(15,14,958,806,25,I,0,.2);rr(0,0,958,806,24);d.c.clip()
 img=picture('chat');rate=2.32;pan=339+66*e(t,1.15,2.05)+198*e(t,5.4,1.3)
 group(0,-pan,0,rate/2);d.c.set_source_surface(img,0,0);d.c.paint()
 times=[.5,2.25,4.18,6.03,7.63];bounds=[180,262,322,397,458,533]
 edge=180
 for i,when in enumerate(times):edge+=e(t,when,.27)*(bounds[i+1]-bounds[i])
 box(0,edge*2,1400,1700,0,'#282C35')
 done();done()
 text('Five messages. Two people.',106,997,31,I,'m','l',943)
 if t<3.97:
  title('One',1154,341,116,t-.28,I,670)
  title('red test.',1154,484,126,t-1.85,R,664)
  if t>2.2:
   group(1488,708,.03,bounce(t,2.25,.4));box(-300,-106,600,212,17,P);box(-300,-106,600,212,17,I,5)
   text('login.test',-249,-32,36,I,'m');text('FAIL   email = ""',-249,45,46,R,'m','l',501);done()
 elif t<7.57:
  title('One',1154,341,116,t-3.97,I,670)
  title('small fix.',1154,484,126,t-4.2,B,673)
  q=bounce(t,4.28,.54);group(1495,702,-.045,q);box(-296,-102,592,204,19,P);box(-296,-102,592,204,19,I,5)
  text('login.test',-249,-25,37,I,'m');text('email = ""',-249,50,48,I,'m');check(206,24,1.62,t-5.98)
  done()
  if t>6.34:note('green!',1389,937,t-6.34,86,G)
 else:
  title('Ship it.',1154,451,152,t-7.49,G,656)
  seal(1458,690,140,'MERGED',t-7.82,G);rays(1458,690,155,t-7.83,B,14)
  for i in range(23):
   a=i*2.4;q=sat((t-7.78-i*.012)/1.55);r=640*q
   group(1458+cos(a)*r,690+sin(a)*r+460*q*q,7*q+a);box(-7,-13,14,26,2,[R,B,M,A][i%4],0,sin(q*pi));done()
 wipe(t,9.47,I)
def terminal(t):
 paper(t,I);border(t,'05     /     NATIVE PAIR                              SEPARATE FROM BROWSER ROOMS',True)
 title('Terminal people?',104,262,120,t,P,1580)
 note('We see you.',1165,326,t-.54,74,M,-.1)
 group(113,376+670*(1-out(t,.16,.61)),-.012);box(17,20,1190,544,26,B);box(0,0,1190,544,26,D);box(0,0,1190,544,26,L,4)
 for i,col in enumerate((R,A,M)):dot(43+34*i,42,10,col)
 text('LINUX + macOS    /    ILLUSTRATED TUI',208,53,25,L,'m')
 line(2,85,1188,85,L,2,.36)
 s='$ chat host --tui';u=sat((t-.58)/.94);text(s[:int(u*len(s))],63,185,60,P,'m')
 if t>1.68:text('after both pins are checked',69,265,37,L,'m','l',1000,e(t,1.68,.27))
 if t>2.2:text('>  Ready for the next one?',67,361,53,M,'m','l',1054,e(t,2.2,.31))
 if t>2.93:
  check(94,447,1.09,t-2.92,M);text('Saved by the other device',155,461,42,P,'r','l',980,out(t,2.94,.6))
 done()
 carrier(1570+33*sin(2*t),615+17*sin(5*t),2.31,t,.07*sin(3*t))
 text('Signed receipt, not a read receipt.',1390,877,31,M,'h','l',451,e(t,3.2,.55))
 wipe(t,5.47,P,-1)
def closure(t):
 paper(t);border(t,'06     /     END ROOM                                          BACK IN THE BROWSER')
 title('Done?',106,358,170,t,I,710)
 title('End the room.',112,516,109,t-.32,B,762)
 title('Up to 30 minutes.',115,658,48,t-.92,I,790,'r')
 title('Or close it sooner.',115,727,48,t-1.15,I,790,'r')
 grab('end',1394+1090*(1-out(t,0,.66)),514,884)
 if t>1.48:
  q=e(t,1.48,1.27);pointer(mix(1186,1588,q),mix(882,626,q)-68*sin(pi*q),t-2.83)
 if t>2.96:
  q=bounce(t,2.96,.4);group(1397,514,-.08,q)
  box(-469,-143,938,286,27,M);box(-469,-143,938,286,27,I,6);text('Room closed.',0,34,105,I,'b','c',830);done()
 note('Copies people kept can still exist.',864,935,t-3.02,55,I,-.05,929)
 disc(t,4.42,1397,514,D)
def outro(t):
 sky(t)
 q=e(t,.0,2.12);x=mix(965,1492,q);y=mix(676,526,q)
 globe(x,y,mix(1096,370,q),1.65+t*.21,t,True)
 if t<1.1:
  group();ink(D,.38*(1-e(t,.45,.64)));d.c.paint();done()
 track=[(mix(-206,1390,i/100),676-465*sin(i*pi/100)) for i in range(101)]
 zz=out(t,0,3.54);xx,yy=route(track,zz,P,4,True,.58) or track[0]
 if zz>0:carrier(xx,yy+17*sin(t*4),1.9+.48*q,t,.11*cos(t*1.7))
 if t>1.1:
  title('Pigeon',114,500,236,t-1.1,P,865)
  note('A room for right now.',134,660,t-1.67,85,M,-.05,893)
  scribble(150,711,735,A,t-2.1)
  text('moneytosms.github.io/pigeon/',131,868,43,P,'m','l',901,e(t,2.3,.57))
  text('v0.9   /   PREVIEW',132,207,33,L,'m','l',470,e(t,1.5,.55))
  text('Relay required. No public endpoint included.',133,975,31,L,'r','l',884,e(t,2.6,.51))
  text('ILLUSTRATED ROUTES',1329,1007,23,L,'m','l',474,e(t,2.65,.5))
 if t>6.58:ink(D,e(t,6.58,.43));d.c.paint()
CUTS=[(0,opening),(5.2,reveal),(12.2,host),(17.2,verify),(23.2,relay),(30.2,desk),(40.2,terminal),(46.2,closure),(51.2,outro)]
FPS=30;DURATION=58.2;FRAMES=round(FPS*DURATION)
def draw(t):
 surf=cairo.ImageSurface(cairo.FORMAT_RGB24,1920,1080);d.init(cairo.Context(surf))
 for mark,fn in reversed(CUTS):
  if t>=mark:fn(t-mark);break
 surf.flush();return surf
if __name__=='__main__':
 from PIL import Image,ImageDraw
 times=[.28,1.3,3.1,4.48,6.4,8.8,11.2,13.8,15.7,18.8,20.8,22.5,24.8,27.2,29.2,31.8,33.3,35.1,37.3,38.7,41.65,44.5,47.97,50.37,52.43,54.7,57.2]
 sheet=Image.new('RGB',(3*512,9*288))
 for n,t in enumerate(times):
  im=draw(t);pic=Image.frombytes('RGB',(1920,1080),im.get_data(),'raw','BGRX').resize((512,288),Image.Resampling.LANCZOS)
  ImageDraw.Draw(pic).text((1,1),str(t),fill='red');sheet.paste(pic,((n%3)*512,(n//3)*288))
 sheet.save('../proof.jpg',quality=90)
