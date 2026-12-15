"""One quick question: Pigeon's illustrative 63-second launch cut."""
import drawing as d
from drawing import *


def frame(t, stamp, col=P):
    paper(t, col)
    border(t, stamp, col in (I, D, H, B))


def headline(t, lines, x=112, y=294, colors=(I, B), size=115, width=790):
    for i, msg in enumerate(lines):
        title(msg, x, y+i*(size+9), size, t-.16*i, colors[i % len(colors)], width)


def tag(x, y, s, col=P, fg=I, w=240):
    box(x,y,w,49,19,col)
    text(s,x+19,y+33,24,fg,'m','l',w-35)


def card(x, y, w, h, t, col=P, tilt=0):
    q=out(t,0,.54)
    group(x,y+105*(1-q),tilt,.88+.12*q)
    box(11,15,w,h,24,I,0,.28)
    box(0,0,w,h,24,col)
    box(0,0,w,h,24,L if col in (I,D) else I,4)


def wipe(t, duration, col=P, reverse=False):
    q=e(t,duration-.28,.28)
    if q<=0:return
    group(1920*(1-q) if not reverse else 1920*q,540,-.12)
    if reverse:
        box(-3200,-1450,3200,2900,0,col)
    else:
        box(0,-1450,3200,2900,0,col)
    line(0,-1400,0,1400,R,13)
    done()


def night(t):
    frame(t,'FIELD NOTES / 00                         AN ILLUSTRATED TEAM STORY',D)
    for i in range(52):
        x=(i*2333+t*(6+i%8))%1920;y=(89+i*i*79)%1080
        star(x,y,3+i%9,L,.19+.21*sin(i+t*2))
    text('DEMO CHECK-IN',957,233,39,M,'m','c')
    remaining=461-int(t)
    text(f'00:{remaining//60:02d}:{remaining%60:02d}',960,483,206,P,'m','c',1120)
    for i,(x,y,s,col) in enumerate(((121,635,'UI READY',M),(668,674,'ONE ROUTE UNTESTED',A),(1360,625,'SLIDES OPEN',L))):
        if t>.35+i*.32:
            card(x,y,440,127,t-.35-i*.32,col,(-.055,.085,-.065)[i])
            text(s,34,80,43,I,'m','l',373);done()
    note('There’s always one more thing.',587,966,t-1.36,59,P,-.04)
    wipe(t,4.0,P)


def friction(t):
    frame(t,'01 / HANDOFF                                     PROJECT ROOM')
    headline(t,('One small','question.'),y=325)
    note('Can we test that route?',132,655,t-.64,72,G)
    card(1025,218,744,510,t,L,-.04)
    tag(36,37,'INTEGRATION',I,P)
    check(68,162,.62,t-.28,G)
    text('Frontend ready',97,176,53,I,'b','l',613)
    check(68,245,.62,t-.46,G)
    text('Demo data seeded',97,259,53,I,'b','l',613)
    text('·  Check the new route',45,341,53,I,'b','l',665)
    stroke(44,368,501,374,R,9,out(t,.55,.57));done()
    if t>1.0:
        card(1138,750,521,133,t-1,A,.035)
        text('No need to jump on a call.',27,84,42,I,'h','l',467);done()
    carrier(316+250*out(t,1.5,1.3),838-50*sin(t*2),1.35,t,-.04)
    wipe(t,4.3,L,True)


def mention(t):
    frame(t,'02 / ASK                                         FLOW ILLUSTRATION',L)
    headline(t,('Tag your','teammate.'),y=333)
    note('Pick the person, not a bot.',123,658,t-.55,62,G)
    card(965,211,790,636,t,D,.018)
    tag(31,30,'# TEAM ROOM',H,P,225)
    line(26,109,764,109,L,2,.32)
    text('MESSAGE',45,177,25,L,'m')
    box(42,201,706,104,20,H)
    phrase='@Mira is the route ready to test?'
    cut=round(len(phrase)*sat((t-.42)/1.65))
    text(phrase[:cut],67,265,37,P,'b','l',646)
    if t>.7:
        box(46,329,402,114,17,I);box(46,329,402,114,17,L,3)
        dot(98,385,27,B);text('M',98,396,33,P,'b','c')
        text('Mira',152,395,48,P)
    if t>1.48:
        f=e(t,1.48,.67);pointer(mix(642,348,f),mix(528,392,f),t-2.12)
    if t>2.3:
        tag(45,520,'ASK QUEUED',M,I,228)
        check(350,546,.72,t-2.3,M)
    done()
    wipe(t,4.6,D)


def in_flight(t):
    frame(t,'03 / IN FLIGHT                    ILLUSTRATED ROUTE, NOT A FIELD TEST',D)
    globe(1385,542,414,.3+t*.41,t,True)
    p=arcpts((249,731),(1781,460),306,120)
    q=out(t,.07,3.08);x,y=route(p,q,P,5,True)
    if q>0:carrier(x,y,1.55,t,.25*sin(t*1.2))
    tag(129,754,'TEAM ROOM',L,I,225)
    if t>1.4:tag(1452,755,'ON THEIR DEVICE',M,I,301)
    title('A question,',124,330,112,t,P,819)
    title('not their workspace.',124,451,87,t-.21,P,1000)
    wipe(t,3.5,P,True)


def review(t):
    frame(t,'04 / PRIVATE REVIEW                              FLOW ILLUSTRATION')
    headline(t,('Mira decides','what to share.'),y=318,size=103,width=816)
    note('Nothing goes to the room as a draft.',115,662,t-.69,64,G,-.06,790)
    card(942,184,836,668,t,D,-.025)
    tag(38,42,'OWNER ONLY',M,I,210)
    text('Request from your team',38,152,48,P,'b','l',756)
    text('Is the route ready to test?',39,220,41,L,'r','l',752)
    if t<.86:
        tag(38,282,'PREPARE DRAFT',L,I,274)
    else:
        box(38,269,760,197,18,H)
        text('Private agent draft',65,332,35,M)
        text('Ready behind the settings flag.',65,399,39,P,'r','l',708)
    if t>1.16:
        tag(41,524,'DECLINE',H,P,174)
        tag(233,524,'EDIT + APPROVE',M,I,306)
    if t>2.31:
        f=e(t,2.31,.72);pointer(mix(669,488,f),mix(422,553,f),t-3.02)
    if t>3.11:check(682,556,.79,t-3.1,M)
    done()
    wipe(t,5.6,L)


def answer(t):
    frame(t,'05 / ROOM                                        STAGED CANDIDATE UI',L)
    text('A reply the team can use.',112,262,115,I,'b','l',1600)
    q=out(t,.18,.54)
    grab('candidate-reply',961,520+185*(1-q),1630,-.015)
    if t>.91:
        p=out(t,.91,.67)
        route(arcpts((529,400),(376,518),53,68),p,R,6,True)
        tag(532,360,'LABELED PIGEON REPLY',P,I,375)
    note('Only the approved answer shows here.',146,884,t-1.24,74,G,-.025,1410)
    wipe(t,5.3,P,True)


def ship(t):
    frame(t,'06 / BACK TO THE DEMO                             FLOW ILLUSTRATION')
    headline(t,('Back to','building.'),y=317,size=112)
    card(962,216,746,553,t,D,.04)
    tag(32,36,'TEST PROJECT / STAGING',H,P,383)
    text('$ run integration checks',40,172,42,P,'m','l',666)
    if t>.5:text('·  settings flag on',40,257,40,L,'m')
    if t>1.1:text('·  route reachable',40,330,40,L,'m')
    if t>1.72:
        text('CHECKS PASS',95,442,49,M,'m')
        check(56,426,.78,t-1.72,M)
    done()
    if t>2:
        for i in range(23):
            a=i*2.4;q=sat((t-2-i*.015)/1.55);r=570*q
            group(1290+cos(a)*r,495+sin(a)*r+280*q*q,7*q+a)
            box(-7,-12,14,24,3,[R,B,M,A][i%4],0,sin(q*pi))
            done()
    note('Demo slot unlocked.',131,789,t-2.04,69,G)
    wipe(t,4.7,D)


SPRITE_COLS=(R,M,A,L)


def sprite(x, y, k, t, col, blink=0):
    """A small pixel bird for the agent watch. Square cells, like the app's sprites."""
    cells=['..xx..','.xxxx.','xxoxxx','xxxxxx','.xxxx.','.x..x.']
    group(x,y+3*sin(t*5+blink),0,k)
    for r,row in enumerate(cells):
        for q,ch in enumerate(row):
            if ch=='x':box(q*12-36,r*12-36,12,12,2,col)
            elif ch=='o':box(q*12-36,r*12-36,12,12,2,I)
    done()


def watch(t):
    frame(t,'07 / YOUR AGENTS                                 STAGED WATCH VIEW')
    headline(t,('Watch your','own agents.'),y=318,size=108)
    note('Steps and ids only. No prompts.',122,662,t-.72,64,G,-.05,800)
    card(938,170,850,720,t,D,-.02)
    tag(36,38,'YOUR AGENTS',M,I,232)
    text('ON THIS COMPUTER',300,72,24,L,'m')
    rows=(('Hazel Egret','NEEDS YOU',R,'asks to run the migration'),
          ('Docs bot','WORKING',M,'editing guide/index.html'),
          ('Hazel Egret · Explore','WORKING',M,'reading crates/rooms'),
          ('Sva crew','YOUR TURN',L,'finished a turn on main'))
    for i,(name,state,col,step) in enumerate(rows):
        a=.3+i*.28
        if t<a:continue
        q=out(t,a,.45);yy=128+i*142;xx=42+(44 if i==2 else 0)
        group(xx+60*(1-q),yy)
        box(0,0,760-(44 if i==2 else 0),122,18,H)
        if i==0 and t>1.7:box(0,0,716,122,18,R,4,.5+.5*sin(t*7))
        sprite(62,61,.82,t,SPRITE_COLS[i%4] if i!=2 else SPRITE_COLS[0],i)
        text(name,124,52,38,P,'b','l',330)
        text(step,124,96,26,L,'m','l',390)
        tag(536-(44 if i==2 else 0),36,state,col,I,190)
        done()
    if t>2.2:
        f=e(t,2.2,.7);pointer(mix(720,690,f),mix(660,195,f),t-2.9)
    done()
    wipe(t,5.3,L)


def board(t):
    frame(t,'08 / YOUR BOARD                                  STAGED DASHBOARD',L)
    headline(t,('See the','road ahead.'),y=318,size=112)
    note('Private until you share counts.',122,662,t-.7,64,G,-.05,800)
    card(950,178,830,700,t,D,.02)
    tag(34,36,'MILESTONE 1',M,I,240)
    text('ESTIMATE',560,72,24,L,'m')
    lanes=(('Rooms',.82,M),('Desktop',.58,L),('Docs',.35,A))
    for i,(name,frac,col) in enumerate(lanes):
        a=.35+i*.22
        if t<a:continue
        yy=150+i*112;q=out(t,a,1.1)
        text(name,40,yy+28,36,P,'b','l',220)
        box(250,yy,500,36,18,H)
        box(250,yy,500*frac*q,36,18,col)
        text(f'{round(frac*q*100)}%',760,yy+30,28,L,'m','r')
    if t>1.3:
        box(40,500,350,150,20,H)
        text('FINISH RANGE',66,548,24,L,'m')
        text('Thu to Mon',66,612,46,P,'b','l',300,e(t,1.3,.4))
        box(418,500,332,150,20,H)
        text('5-HOUR BLOCK',444,548,24,L,'m')
        q=out(t,1.5,1.2)
        box(444,580,280,28,14,I);box(444,580,280*.64*q,28,14,A)
        text(f'{round(64*q)}% used',444,636,26,P,'m')
    done()
    wipe(t,5.3,D,True)


def autonomy(t):
    frame(t,'09 / YOUR RULES                                   STAGED SETTINGS',D)
    title('You decide how far',112,300,98,t,P,1000)
    title('your pigeon goes.',112,410,98,t-.18,P,1000)
    levels=(('ASK','You start and send.',L),('DRAFT','It drafts. You send.',M),('AUTO','Sends inside your rules.',A))
    pick=1 if t<3.5 else 2
    for i,(lvl,what,col) in enumerate(levels):
        a=.4+i*.25
        if t<a:continue
        card(112+i*560,500,520,180,t-a,H,(-.03,.02,-.02)[i])
        box(28,26,150,50,18,col if i==pick else I)
        text(lvl,103,61,28,I if i==pick else P,'m','c',130)
        text(what,30,140,36,P,'b','l',460)
        done()
    if t>1.6:
        f=e(t,1.6,.6);pointer(mix(900,775,f),mix(900,560,f),t-2.2) if t<2.9 else None
    if t>2.9:
        f=e(t,2.9,.6);pointer(mix(775,1335,f),560,t-3.5)
    names=('CLAUDE CODE','CODEX','OPENCODE','ANTIGRAVITY','QWEN CODE','GOOSE','+ MORE OVER ACP')
    x=112
    for i,n in enumerate(names):
        if t<1+i*.1:break
        w=28+len(n)*17
        tag(x,770,n,M if i<6 else A,I,w);x+=w+18
    note('Auto stays off until you turn it on.',118,935,t-1.9,60,M,-.03,1200)
    wipe(t,5.3,A)


def recap(t):
    frame(t,'FIELD NOTES / THE QUICK LOOP                         AN ILLUSTRATION',A)
    title('One quick question.',112,280,129,t,I,1610)
    for i,(x,label,symbol,col) in enumerate(((127,'ASK','@',L),(691,'REVIEW','check',M),(1255,'REPLY','mail',P))):
        if t>i*.62:
            card(x,399,504,374,t-i*.62,col,(-.065,.025,.066)[i])
            if symbol=='check':check(250,149,2.42,t-i*.62,B)
            elif symbol=='mail':mail(250,149,1.56,.10,L)
            else:text(symbol,250,201,166,B,'b','c',280)
            text(label,251,303,51,I,'m','c',425);done()
    if t>1.9:
        carrier(1558+125*out(t,1.9,1.2),898-35*sin(t*2),1.04,t,.11)
        note('And keep the momentum.',142,953,t-1.9,63,I)
    wipe(t,5.4,D,True)


def outro(t):
    frame(t,'PIGEON / MILESTONE CANDIDATE',D)
    globe(1480,542,367,.48+t*.24,t,True)
    p=arcpts((1885,814),(1480,530),211,128)
    q=out(t,0,1.8);x,y=route(p,q,P,4,True)
    carrier(x,y,1.96,t,.15*sin(t))
    title('Pigeon',138,490,245,t,P,890)
    note('Tag a teammate. Reach their pigeon.',148,657,t-.63,76,M,-.035,968)
    text('moneytosms.github.io/pigeon/',150,810,43,P,'m','l',975,e(t,.81,.48))
    text('Illustrated workflow · Signed-in field trial pending.',150,951,28,L,'r','l',1050,e(t,1.05,.5))
    if t>9.53:ink(D,e(t,9.53,.5));d.c.paint()


CUTS=[(0,night),(4,friction),(8.3,mention),(12.9,in_flight),(16.4,review),(22,answer),(27.3,ship),(32,watch),(37.3,board),(42.6,autonomy),(48,recap),(53.4,outro)]
FPS=30
DURATION=63.5
FRAMES=round(FPS*DURATION)


def draw(t):
    surf=cairo.ImageSurface(cairo.FORMAT_RGB24,1920,1080)
    d.init(cairo.Context(surf))
    for mark, fn in reversed(CUTS):
        if t>=mark:
            fn(t-mark)
            break
    surf.flush()
    return surf


if __name__=='__main__':
    from PIL import Image,ImageDraw
    times=[1.5,6,10,15,20.4,25,29.9,34.5,36.5,40,42,45,47,51,61]
    sheet=Image.new('RGB',(3*512,5*288))
    for n,t in enumerate(times):
        im=draw(t)
        pic=Image.frombytes('RGB',(1920,1080),im.get_data(),'raw','BGRX').resize((512,288),Image.Resampling.LANCZOS)
        ImageDraw.Draw(pic).text((6,5),str(t),fill='red')
        sheet.paste(pic,((n%3)*512,(n//3)*288))
    sheet.save('../pigeon-film-proof.jpg',quality=92)
