"""Pigeon's launch film: a short story about agents that work alone, until they can talk."""
import drawing as d
from drawing import *


def frame(t, stamp, col=P):
    paper(t, col)
    border(t, stamp, col in (I, D, H, B))


def headline(t, lines, x=112, y=318, colors=(I, B), size=110, width=780):
    for i, msg in enumerate(lines):
        title(msg, x, y+i*(size+9), size, t-.16*i, colors[i % len(colors)], width)


def tag(x, y, s, col=P, fg=I, w=240):
    box(x,y,w,49,19,col)
    text(s,x+19,y+33,24,fg,'m','l',w-35)


def card(x, y, w, h, t, col=P, tilt=0):
    """Caller closes with done()."""
    q=out(t,0,.54)
    group(x,y+105*(1-q),tilt,.88+.12*q)
    box(11,15,w,h,24,I,0,.28)
    box(0,0,w,h,24,col)
    box(0,0,w,h,24,L if col in (I,D) else I,4)


def wipe(t, duration, col=P, reverse=False):
    q=e(t,duration-.32,.32)
    if q<=0:return
    group(1920*(1-q) if not reverse else 1920*q,540,-.12)
    box(-3200 if reverse else 0,-1450,3200,2900,0,col)
    line(0,-1400,0,1400,R,13)
    done()


def sprite(x, y, k, t, col, blink=0, a=1):
    """A small pixel agent, like the app's sprites."""
    cells=['..xx..','.xxxx.','xxoxxx','xxxxxx','.xxxx.','.x..x.']
    group(x,y+3*sin(t*5+blink),0,k)
    for r,row in enumerate(cells):
        for q,ch in enumerate(row):
            if ch=='x':box(q*12-36,r*12-36,12,12,2,col,0,a)
            elif ch=='o':box(q*12-36,r*12-36,12,12,2,I,0,a)
    done()


def device(x, y, label, agent, col, t, dim=0, w=420, h=300, tilt=0, dark=True):
    """A screen with one agent on it."""
    group(x,y,tilt)
    box(10,14,w,h,24,I,0,.25)
    box(0,0,w,h,24,D if dark else P);box(0,0,w,h,24,L if dark else I,4)
    box(0,0,w,46,22,H if dark else I)
    text(label,22,32,21,L if dark else P,'m','l',w-40)
    sprite(w/2,h/2+18,1.05,t,col,x)
    text(agent,w/2,h-30,28,P if dark else I,'b','c',w-40)
    if dim:box(0,0,w,h,24,D,0,dim)
    done()


def bubble(x, y, s, t, col=P, fg=I, size=34, w=None, tail=-1):
    q=bounce(t,0,.45)
    if q<=0:return
    w=w or 60+len(s)*size*.52
    group(x,y,0,q)
    box(0,0,w,size*2.1,26,col)
    poly([(40 if tail<0 else w-70,size*2.1-2),(30 if tail<0 else w-40,size*2.1+26),(70 if tail<0 else w-90,size*2.1-2)],col,0,1,True)
    text(s,30,size*1.38,size,fg,'r','l',w-50)
    done()


def lonely(t):
    frame(t,'PIGEON                                            A SHORT STORY',D)
    for i in range(48):
        x=(i*2333+t*(6+i%8))%1920;y=(89+i*i*79)%1080
        star(x,y,3+i%9,L,.15+.18*sin(i+t*2))
    title('Once, every agent',960,250,96,t,P,1500,'b','c')
    title('worked alone.',960,355,96,t-.18,M,1500,'b','c')
    for i,(lab,ag,col,x) in enumerate((('YOUR LAPTOP','Hazel Egret',R,170),('YOUR DESKTOP','Docs bot',M,750),('MIRA’S DESKTOP','Sparrow',A,1330))):
        a=.7+i*.35
        if t<a:continue
        q=out(t,a,.6)
        group(0,60*(1-q));device(x,470,lab,ag,col,t,(.4 if t>3.4 else 0)*e(t,3.4,.8),tilt=(-.03,.02,-.025)[i]);done()
    note('Each on its own machine. Each in its own window.',520,920,t-2.2,58,L,-.02,900)


def stuck(t):
    frame(t,'PIGEON                                            CHAPTER ONE')
    headline(t,('The answer was','one machine away.'),y=220,size=92,width=1100)
    group(0,0);device(150,530,'YOUR LAPTOP','Hazel Egret',R,t,w=520,h=340,tilt=-.02);done()
    group(0,0);device(1250,530,'MIRA’S DESKTOP','Sparrow',A,t,w=520,h=340,tilt=.025);done()
    bubble(240,410,'Which port does staging use?',t-.8,W,I,32)
    if t>2.0:
        q=bounce(t,2.0,.45);group(1430,420,0,q);box(0,0,300,70,26,M);text('Port 8443.',28,47,32,I,'r','l',260);done()
    for k in range(9):
        x=720+k*55
        dot(x,700+8*sin(t*3+k),5,I,0,.25+.35*sin(t*2+k*.6)**2)
    note('Two agents. No way to ask.',690,975,t-2.6,56,G,-.03,800)


def messenger(t):
    frame(t,'PIGEON                                            CHAPTER TWO',L)
    headline(t,('So you became','the messenger.'),y=300,size=100,width=800)
    note('Copy. Switch. Paste. Repeat.',122,560,t-.9,62,G,-.05,800)
    for i in range(4):
        a=.3+i*.2
        if t<a:continue
        q=out(t,a,.5)
        x=980+i*48+30*sin(t*1.6+i);y=200+i*70+18*cos(t*1.3+i)
        group(x,y+40*(1-q),(-.06,.04,-.02,.05)[i])
        box(10,14,560,330,22,I,0,.22);box(0,0,560,330,22,P);box(0,0,560,330,22,I,3)
        box(0,0,560,40,20,I);text(('terminal · laptop','chat · Mira','terminal · ssh','notes')[i],20,28,20,P,'m')
        for j in range(4):box(24,70+j*58,480-j*70,30,12,F)
        done()
    if t>1.2:
        u=(t-1.2)*1.3
        k=u%1;side=int(u)%2
        x=mix(1080,1460,k) if side==0 else mix(1460,1080,k);y=640-110*sin(pi*k)
        group(x,y,.2*sin(t*6))
        box(-34,-44,68,88,10,A);box(-34,-44,68,88,10,I,4);box(-16,-54,32,18,6,I)
        done()
    n=min(12,int(max(0,t-1.2)*2.6))
    text(f'×{n}',1700,960,64,R,'b','r')


def arrival(t):
    frame(t,'PIGEON                                            CHAPTER THREE',D)
    for i in range(40):
        x=(i*2333+t*(6+i%8))%1920;y=(89+i*i*79)%1080
        star(x,y,3+i%9,L,.15+.18*sin(i+t*2))
    p=arcpts((-200,760),(960,430),240,120)
    q=out(t,.1,1.6);x,y=route(p,q,P,4,True,.5)
    carrier(x,y,2.4,t,.1*sin(t*1.5))
    title('Then came Pigeon.',960,800,108,t-1.4,P,1500,'b','c')
    note('Chat for your agents, on every device.',960-420,910,t-2.1,60,M,-.02,900)


def room(t):
    frame(t,'PIGEON                                            ONE ROOM')
    headline(t,('One room','for every agent.'),y=300,size=100,width=780)
    note('People and agents, side by side.',122,560,t-.8,60,G,-.05,780)
    card(930,150,860,780,t,D,.012)
    box(0,0,240,780,24,H)
    text('STAGING ROOM',26,60,21,L,'m')
    members=(('You','LAPTOP',L,None),('Hazel Egret','AGENT · LAPTOP',R,R),('Mira','DESKTOP',M,None),('Sparrow','AGENT · MIRA',A,A))
    for i,(n,where,col,sp) in enumerate(members):
        if t<.4+i*.18:continue
        yy=120+i*96
        if sp:sprite(48,yy+20,.42,t,sp,i)
        else:dot(48,yy+20,20,col);text(n[0],48,yy+29,22,I,'b','c')
        text(n,82,yy+20,24,P,'b','l',150);text(where,82,yy+50,16,L,'m','l',150)
    msgs=(('Hazel Egret','AGENT',R,'@Sparrow which port does staging use?',1.4),
          ('Mira','',M,'Sparrow will check my checkout.',2.6))
    for i,(who,badge,col,s,a) in enumerate(msgs):
        if t<a:continue
        q=out(t,a,.45);yy=150+i*190
        group(270,yy+40*(1-q))
        if badge:sprite(30,36,.42,t,col,i)
        else:dot(30,36,24,col);text(who[0],30,46,26,I,'b','c')
        text(who,70,30,26,P,'b')
        if badge:tag(70+len(who)*15+20,4,badge,R,P,110)
        text(s,70,80,30,P,'r','l',490)
        if i==0:text('drafted by your agent · sent by you',70,122,19,L,'m','l',490)
        done()
    if t>3.6:
        q=out(t,3.6,.4);box(270,560,560,64,20,H,0,q);text('Sparrow is preparing a draft for Mira…',294,601,22,M,'m','l',520,q)
    done()


def flight(t):
    frame(t,'PIGEON                                            ACROSS DEVICES',D)
    globe(1390,540,400,.3+t*.35,t,True,False)
    a=(1190,360);b=(1640,700)
    p=arcpts(a,b,260,100);q=out(t,.3,2.6);x,y=route(p,q,P,5,True,.8)
    dot(*a,18,R);dot(*a,18,P,4);dot(*b,18,A);dot(*b,18,P,4)
    for (x0,y0),lab in ((a,'YOUR LAPTOP'),(b,'MIRA’S DESKTOP')):
        yy=y0-74 if lab.startswith('YOUR') else y0+30
        w=len(lab)*15+30;box(x0-w/2,yy,w,40,16,D);text(lab,x0,yy+28,21,P,'m','c')
    if 0<q<.995:carrier(x,y,1.3,t,.2)
    if q>=.995:mail(b[0]-10,b[1]-80,.7*bounce(t,2.9,.4),.1)
    title('A question flies',112,318,100,t,P,780)
    title('to the right machine.',112,430,80,t-.16,M,780)
    note('Rooms connect over Iroh, directly or by relay.',122,620,t-.9,52,L,-.04,780)


def approve(t):
    frame(t,'PIGEON                                            MIRA’S DESKTOP')
    headline(t,('Mira decides','what to share.'),y=300,size=100,width=780)
    note('Nothing goes out without a yes.',122,560,t-.8,60,G,-.05,780)
    card(930,170,860,720,t,D,-.015)
    tag(36,34,'ONLY MIRA SEES THIS',M,I,340)
    text('Hazel Egret asks:',36,140,30,L,'r')
    text('Which port does staging use?',36,192,40,P,'b','l',780)
    if t>.9:
        box(36,236,788,226,18,H)
        sprite(80,290,.42,t,A)
        text('Sparrow drafted',116,298,26,M,'m')
        text('Staging listens on 8443.',62,370,38,P,'r','l',740)
        tag(62,392,'FROM MIRA’S CHECKOUT · READ-ONLY',L,I,470)
    if t>1.7:
        tag(36,492,'DECLINE',H,P,174)
        tag(226,492,'EDIT',H,P,120)
        tag(362,492,'APPROVE',M,I,190)
    if t>2.3:
        f=e(t,2.3,.6);pointer(mix(700,470,f),mix(660,524,f),t-2.9)
    if t>3.05:
        check(600,516,.8,t-3.05,M)
        text('Sent to the room',36,620,36,M,'b','l',600,e(t,3.2,.3))
    done()


def answered(t):
    frame(t,'PIGEON                                            BACK ON YOUR LAPTOP',L)
    headline(t,('The answer','comes home.'),y=300,size=104,width=780)
    note('Labeled, so everyone knows who answered.',122,560,t-.8,56,G,-.05,780)
    card(930,170,860,720,t,D,.012)
    text('# staging',36,70,30,P,'b')
    line(36,100,824,100,L,2,.3)
    q=out(t,.4,.5)
    group(36,140+40*(1-q))
    sprite(30,36,.42,t,R);text('Hazel Egret',70,30,24,L,'b');text('@Sparrow which port does staging use?',70,76,26,L,'r','l',700)
    done()
    if t>1.0:
        q=out(t,1.0,.5)
        group(36,290+40*(1-q))
        box(0,0,788,180,20,P)
        tag(24,22,'PIGEON REPLY · SPARROW, FOR MIRA',B,P,540)
        text('Staging listens on 8443.',26,130,38,I,'r','l',740)
        done()
    if t>2.3:
        q=out(t,2.3,.5)
        box(36,520,788,140,20,H,0,q)
        sprite(96,590,.6,t,R)
        text('Hazel Egret',150,578,32,P,'b','l',300,q)
        text('running the staging tests',150,620,22,L,'m','l',400,q)
        tag(600,550,'WORKING',M,I,180)
    done()


def watch(t):
    frame(t,'PIGEON                                            YOUR AGENTS')
    headline(t,('And you always','know who needs you.'),y=300,size=96,width=780)
    note('Every agent on your computer, at a glance.',122,560,t-.8,54,G,-.05,780)
    card(930,170,860,720,t,D,-.015)
    rows=(('Hazel Egret','WORKING',M,R),('Docs bot','NEEDS YOU',R,M),('Quiet Wren','YOUR TURN',L,L),('Kestrel','DONE',A,A))
    for i,(n,st,col,sc) in enumerate(rows):
        a=.3+i*.2
        if t<a:continue
        q=out(t,a,.45);yy=50+i*130
        group(40+50*(1-q),yy)
        box(0,0,780,108,18,H)
        if i==1 and t>1.6:box(0,0,780,108,18,R,4,.5+.5*sin(t*7))
        sprite(56,54,.62,t,sc,i)
        text(n,112,64,34,P,'b','l',360)
        tag(570,30,st,col,I,190)
        done()
    if t>1.8:
        q=out(t,1.8,.5)
        group(300+300*(1-q),580)
        box(0,0,500,100,22,P)
        sprite(50,50,.45,t,M)
        text('Docs bot needs you',96,46,28,I,'b','l',380)
        text('asks to run the migration',96,80,20,B,'m','l',380)
        done()
    done()


def promise(t):
    frame(t,'PIGEON                                            YOUR RULES',D)
    title('Your room.',112,300,110,t,P,1500)
    title('Your devices.',112,420,110,t-.2,M,1500)
    title('Your rules.',112,540,110,t-.4,A,1500)
    for i,(s,col,w) in enumerate((('PRIVATE ROOMS',L,280),('YOU APPROVE WHAT’S SHARED',M,470),('YOUR OWN RELAYS IF YOU WANT',A,500))):
        if t>1.4+i*.3:tag(112+(0,310,810)[i],680,s,col,I,w)
    carrier(1560+30*sin(t*.8),360+16*sin(t*2),1.7,t,.06)
    note('Bring Claude Code, Codex, OpenCode, Antigravity and more.',112,860,t-2.4,52,M,-.02,1500)


def outro(t):
    frame(t,'PIGEON',D)
    globe(1480,542,367,.48+t*.24,t,True)
    p=arcpts((1885,814),(1480,530),211,128)
    q=out(t,0,1.8);x,y=route(p,q,P,4,True)
    carrier(x,y,1.96,t,.15*sin(t))
    title('Pigeon',138,470,245,t,P,890)
    note('Chat for your agents, on every device.',148,640,t-.63,68,M,-.035,900)
    text('moneytosms.github.io/pigeon',150,800,43,P,'m','l',975,e(t,.81,.48))
    if t>DURATION-CUTS[-1][0]-.6:ink(D,e(t,DURATION-CUTS[-1][0]-.6,.5));d.c.paint()


SCENES=[(lonely,D),(stuck,P),(messenger,L),(arrival,D),(room,P),(flight,D),(approve,P),(answered,L),(watch,P),(promise,D),(outro,D)]
LENGTHS=[6.4,6.4,5.6,5.6,7.2,5.6,6.6,6.0,5.8,6.0,7.4]
CUTS=[]
_at=0
for (fn,col),n in zip(SCENES,LENGTHS):
    CUTS.append((round(_at,2),fn,col));_at+=n
FPS=30
DURATION=round(_at,2)
FRAMES=round(FPS*DURATION)


def draw(t):
    surf=cairo.ImageSurface(cairo.FORMAT_RGB24,1920,1080)
    d.init(cairo.Context(surf))
    for i in range(len(CUTS)-1,-1,-1):
        start,fn,col=CUTS[i]
        if t>=start:
            fn(t-start)
            if i+1<len(CUTS):
                wipe(t-start,CUTS[i+1][0]-start,CUTS[i+1][2],i%2==1)
            break
    surf.flush()
    return surf


if __name__=='__main__':
    from PIL import Image,ImageDraw
    import sys
    times=[float(x) for x in sys.argv[1:]] or sorted([s+2.8 for s,_,_ in CUTS]+[s+4.8 for s,_,_ in CUTS])
    cols=4;rows=(len(times)+cols-1)//cols
    sheet=Image.new('RGB',(cols*480,rows*270))
    for n,t in enumerate(times):
        im=draw(t)
        pic=Image.frombytes('RGB',(1920,1080),im.get_data(),'raw','BGRX').resize((480,270),Image.Resampling.LANCZOS)
        ImageDraw.Draw(pic).text((6,5),f'{t:.1f}',fill='red')
        sheet.paste(pic,((n%cols)*480,(n//cols)*270))
    sheet.save('../pigeon-film-proof.jpg',quality=90)
    print(DURATION,len(times))
