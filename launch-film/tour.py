"""Everything in 0.9: Pigeon's illustrated feature tour, in the launch film's paper style."""
import drawing as d
from drawing import *
from film import frame, headline, tag, card, wipe, sprite


def cmd(x, y, s, t, dark=False, w=None):
    """A command chip: monospace on a soft panel, typed in."""
    w=w or 70+len(s)*16
    q=out(t,0,.4)
    if q<=0:return
    box(x,y,w,52,14,H if dark else I,0,q)
    cut=round(len(s)*sat(t/.7))
    text('$ '+s[:cut],x+18,y+35,25,M if dark else P,'m','l',w-30,q)


def pill(x, y, s, on, w, dark=True):
    box(x,y,w,44,18,M if on else (H if dark else L))
    text(s,x+w/2,y+30,21,I if on else (L if dark else I),'m','c',w-20)


def speaker(x, y, t, col=I):
    poly([(x-18,y-10),(x-6,y-10),(x+8,y-24),(x+8,y+24),(x-6,y+10),(x-18,y+10)],col,0,1,True)
    for i in range(3):
        r=22+i*16;a=.55+.45*sin(t*7-i*1.3)
        c=d.c;c.new_sub_path();c.arc(x+8,y,r,-.7,.7);fill(col,4,a)


def opener(t):
    frame(t,'PIGEON / FEATURE TOUR                     0.9 CANDIDATE · FICTIONAL DATA',D)
    for i in range(48):
        x=(i*2333+t*(6+i%8))%1920;y=(89+i*i*79)%1080
        star(x,y,3+i%9,L,.17+.2*sin(i+t*2))
    title('What’s in Pigeon 0.9.',960,420,128,t,P,1640,'b','c')
    labels=(('YOUR AGENTS',M),('YOUR BOARD',L),('YOUR TEAM',A),('YOUR RULES',R))
    for i,(s,col) in enumerate(labels):
        a=.7+i*.28
        if t<a:continue
        q=bounce(t,a,.45);w=310
        group(255+i*370+w/2,560,(-.05,.04,-.03,.05)[i],q)
        box(-w/2,-34,w,68,24,col);text(s,0,12,30,I,'m','c',w-30)
        done()
    p=arcpts((-120,1030),(2050,960),120,140)
    x,y=route(p,sat((t-.2)/4.2),P,4,True,.55)
    carrier(x,y,1.25,t,.18*sin(t*1.3))
    note('A quick tour, one feature at a time.',600,750,t-1.9,62,M,-.03,900)


def watch(t):
    frame(t,'01 / AGENT WATCH                                 STAGED AGENTS PAGE')
    headline(t,('Watch every','agent.'),y=318,size=110)
    note('Steps and ids. Never prompts.',122,662,t-.7,64,G,-.05,800)
    cmd(122,760,'pigeon watch',t-1.1)
    card(930,170,860,730,t,D,-.02)
    live=t>3.3
    for i,s in enumerate(('LIVE','LIST','TIMELINE')):
        pill(36+i*176,34,s,(i==0)==live,160)
    text('ON THIS COMPUTER',824,64,22,L,'m','r')
    if not live:
        rows=(('Hazel Egret','NEEDS YOU',R,'asks to run the migration',0),
              ('Docs bot','WORKING',M,'editing guide/index.html',1),
              ('Hazel Egret · Explore','WORKING',M,'reading crates/rooms',0),
              ('Sva crew','YOUR TURN',L,'finished a turn on main',3),
              ('Quiet Wren','DONE',A,'finished 4 minutes ago',2))
        for i,(name,state,col,step,s) in enumerate(rows):
            a=.3+i*.22
            if t<a:continue
            q=out(t,a,.45);sub=i==2;yy=110+i*120;xx=40+(44 if sub else 0);w=780-(44 if sub else 0)
            group(xx+60*(1-q),yy)
            box(0,0,w,104,18,H)
            if i==0 and t>1.6:box(0,0,w,104,18,R,4,.5+.5*sin(t*7))
            sprite(56,52,.7,t,(R,M,A,L)[s],i)
            text(name,112,46,34,P,'b','l',340)
            text(step,112,86,23,L,'m','l',400)
            tag(w-210,28,state,col,I,190)
            done()
    else:
        u=t-3.3
        folders=(('~/pigeon',150),('~/sva',470))
        agents=(('Hazel Egret',120,R,0),('Docs bot',300,M,1),('Sva crew',470,L,3))
        subs=(('Explore',80,R),('Plan',200,R))
        for i,(f,y) in enumerate(folders):
            q=out(u,i*.12,.4)
            box(40,y+90,190,58,16,H,0,q);text(f,135,y+127,24,P,'m','c',170,q)
        for i,(name,y,col,s) in enumerate(agents):
            q=out(u,.2+i*.15,.45)
            if q<=0:continue
            src=150 if i<2 else 470
            p=arcpts((230,src+119),(330,y+119),0,24)
            route(p,q,L,3,False,.6)
            if col!=L:
                v=(u*.9+i*.3)%1;xx,yy=p[int(v*24)];dot(xx,yy,6,A)
            box(330,y+84,250,70,18,H,0,q);sprite(372,y+119,.5,t,(R,M,A,L)[s],i)
            text(name,410,y+128,26,P,'b','l',160,q)
        for i,(name,y,col) in enumerate(subs):
            q=out(u,.6+i*.15,.45)
            if q<=0:continue
            p=arcpts((580,239),(640,y+119),0,24);route(p,q,L,3,False,.6)
            v=(u*1.1+i*.4)%1;xx,yy=p[int(v*24)];dot(xx,yy,6,A)
            box(640,y+90,170,58,16,H,0,q);text(name,725,y+127,24,L,'m','c',150,q)
        text('Folders, agents, subagents. Edges to working agents move.',40,690,24,L,'m','l',760,e(u,.9,.4))
    done()


def alerts(t):
    frame(t,'02 / ALERTS                                      STAGED NOTIFICATION',L)
    headline(t,('Know the moment','one needs you.'),y=318,size=100,width=780)
    note('The chirp is optional.',122,640,t-.8,64,G,-.05,800)
    cmd(122,740,'pigeon notify agents on',t-1.1)
    cmd(122,812,'pigeon notify sound on',t-1.5)
    # A desktop with the Agents sidebar and a toast in the corner.
    card(980,180,800,640,t,P,.015)
    box(0,0,800,56,24,I);dot(36,28,8,R);dot(62,28,8,A);dot(88,28,8,M)
    text('Pigeon',400,38,24,P,'m','c')
    for i,s in enumerate(('Agents','Board','Usage','Requests')):
        text(s,40,130+i*70,32,I,'b' if i==0 else 'r','l',200)
    if t>.95:
        q=bounce(t,.95,.4);group(212,118,0,q);dot(0,0,22,R);text('1',0,10,26,P,'b','c');done()
    line(270,80,270,610,L,3)
    for i,(n,st,col) in enumerate((('Docs bot','WORKING',M),('Sva crew','YOUR TURN',L))):
        box(300,96+i*92,470,74,16,F)
        sprite(340,133+i*92,.45,t,col,i)
        text(n,380,143+i*92,28,I,'b','l',200)
        tag(600,108+i*92,st,col,I,150)
    q=out(t,.9,.55)
    group(300+460*(1-q),380)
    box(10,14,470,190,24,I,0,.25);box(0,0,470,190,24,D)
    sprite(64,72,.6,t,R)
    text('Hazel Egret needs you',118,64,32,P,'b','l',330)
    text('asks to run the migration',118,106,23,L,'m','l',330)
    tag(118,128,'OPEN',M,I,110)
    done()
    if t>1.3:speaker(700,318,t,I)
    done()


def control(t):
    frame(t,'03 / AGENT CONTROL                               STAGED AGENT DETAIL')
    headline(t,('Pause. Stop.','Message. Peek.'),y=318,size=104,width=780)
    note('Opt-in hooks, for Claude Code.',122,640,t-.8,62,G,-.05,800)
    cmd(122,740,'pigeon watch setup claude --control',t-1.1,w=640)
    card(930,160,860,760,t,D,-.015)
    box(36,32,788,120,20,H)
    sprite(98,92,.72,t,R)
    text('Hazel Egret',160,84,40,P,'b','l',380)
    text('editing crates/rooms/src/lib.rs',160,128,24,L,'m','l',420)
    paused=1.3<t<2.9
    tag(610,70,'PAUSED' if paused else 'WORKING',A if paused else M,I,190)
    btns=(('RESUME' if paused else 'PAUSE',36),('STOP',236),('MESSAGE',436),('PEEK',636))
    if paused:text('Its next tool call waits until you resume.',36,320,28,A,'r','l',780,e(t,1.4,.3))
    for s,x in btns:
        box(x,184,188,56,18,P if s!='STOP' else R);text(s,x+94,221,24,I if s!='STOP' else P,'m','c',160)
    if 1.0<t<1.5:pointer(150,230,t-1.4)
    if 2.4<t<3.0:pointer(560,230,t-2.9)
    if t>2.9:
        box(36,276,788,96,18,P)
        phrase='Use the staging database, not prod.'
        cut=round(len(phrase)*sat((t-2.95)/.9))
        text(phrase[:cut],60,334,30,I,'r','l',740)
        if t>3.9:tag(36,390,'DELIVERED AT ITS NEXT STEP',M,I,400)
    if 4.3<t<4.8:pointer(760,230,t-4.7)
    if t>4.75:
        q=out(t,4.75,.5)
        box(36,470+40*(1-q),788,230,18,H)
        text('LATEST REPLY',62,520,22,L,'m')
        text('Switched the seed script to staging.',62,580,32,P,'r','l',740,q)
        text('Running the room tests next.',62,630,32,P,'r','l',740,q)
    done()


def changes(t):
    frame(t,'04 / CHANGE REVIEW                               STAGED CHANGES VIEW',D)
    title('Review what',112,318,108,t,P,820)
    title('it changed.',112,435,108,t-.16,M,820)
    note('Sensitive files are counted, never shown.',122,640,t-.8,56,M,-.05,760)
    cmd(122,740,'pigeon watch changes',t-1.1,True)
    cmd(122,812,'pigeon watch diff',t-1.4,True)
    card(930,160,860,760,t,P,.015)
    tag(34,32,'CHANGES VS HEAD',I,P,300)
    files=(('src/lib.rs','+42','−7'),('src/rooms.rs','+12','−3'),('tests/e2e.rs','+30',''),)
    for i,(f,a,r) in enumerate(files):
        if t<.4+i*.2:continue
        yy=112+i*66
        box(34,yy,300,54,14,L if i==0 else F)
        text(f,52,yy+36,22,I,'m','l',170);text(a,250,yy+36,21,G,'m','r');text(r,318,yy+36,21,R,'m','r')
    if t>1.1:text('+ 1 hidden file',52,348,22,B,'m','l',260)
    lines=(('-','let route = None;'),('+','let route = flags.get("route");'),('+','if route.is_some() {'),('+','    rooms.open(route)?;'),('+','}'),(' ','Ok(())'))
    box(360,112,466,400,16,F)
    for i,(k,s) in enumerate(lines):
        a=.7+i*.13
        if t<a:continue
        yy=134+i*58
        if k!=' ':box(372,yy,442,48,10,'#D9F2E6' if k=='+' else '#FBDCD3')
        text(k+' '+s,386,yy+33,21,I,'m','l',414)
    if t>2.6:
        box(34,550,792,90,16,W);box(34,550,792,90,16,I,3)
        phrase='Rename the flag to route_ready.'
        cut=round(len(phrase)*sat((t-2.7)/.9))
        text(phrase[:cut],58,606,30,I,'r','l',560)
    if t>3.7:
        box(34,660,300,60,18,M);text('SEND FEEDBACK',184,699,23,I,'m','c',270)
        if t<4.3:pointer(250,700,t-4.2)
    if t>4.3:check(380,692,.75,t-4.3,G);text('Sent at its next step',420,702,26,G,'b','l',380,e(t,4.4,.3))
    done()


def costs(t):
    frame(t,'05 / COST, PINS AND TAGS                         STAGED LIST VIEW',L)
    headline(t,('Cost, pins','and tags.'),y=318,size=110)
    note('Estimated from local records, when usage is on.',122,640,t-.8,52,G,-.05,780)
    cmd(122,740,'pigeon watch tag KEY release',t-1.1,w=520)
    card(930,160,860,760,t,D,.015)
    text('GROUP BY',38,72,22,L,'m')
    for i,s in enumerate(('STATE','FOLDER','TAG')):
        pill(180+i*150,38,s,(i==2) if t>1 else (i==0),136)
    groups=(('#release',(('Hazel Egret','$1.84',R,True),('Docs bot','$0.42',M,False))),
            ('#sva',(('Sva crew','$0.91',L,False),)))
    yy=120
    for g,(name,rows) in enumerate(groups):
        if t<1.1+g*.5:break
        text(name,38,yy+40,30,A,'b');yy+=62
        for j,(n,cost,col,pinned) in enumerate(rows):
            q=out(t,1.2+g*.5+j*.18,.4)
            group(36+50*(1-q),yy)
            box(0,0,788,92,18,H)
            sprite(52,46,.55,t,col,j)
            text(n,100,58,32,P,'b','l',380)
            if pinned:star(470,44,22,A);text('PINNED',500,54,22,A,'m')
            text(cost,760,58,34,P,'m','r')
            done()
            yy+=108
        yy+=14
    if t>2.6:
        line(38,yy+10,822,yy+10,L,2,.4)
        text('ESTIMATED TOTAL',38,yy+66,24,L,'m')
        text('$3.17 today',822,yy+68,40,M,'b','r',300,e(t,2.6,.4))
    done()


def board(t):
    frame(t,'06 / YOUR BOARD                                  STAGED BOARD PAGE')
    headline(t,('A board that','keeps up.'),y=318,size=110)
    note('Your agent can build it and refresh it on a timer.',122,640,t-.8,50,G,-.05,780)
    cmd(122,740,'pigeon board',t-1.1)
    card(930,160,860,760,t,D,-.02)
    view=0 if t<2.9 else 1
    for i,s in enumerate(('PROGRESS','KANBAN','TABLE','ACTIVITY')):
        pill(36+i*198,34,s,i==view,184)
    if view==0:
        lanes=(('Rooms',.82,M),('Desktop',.58,L),('Docs',.35,A),('Release',.2,R))
        for i,(name,frac,col) in enumerate(lanes):
            a=.35+i*.18
            if t<a:continue
            yy=130+i*96;q=out(t,a,1.1)
            text(name,40,yy+30,34,P,'b','l',220)
            box(250,yy,480,36,18,H);box(250,yy,480*frac*q,36,18,col)
            text(f'{round(frac*q*100)}%',822,yy+30,28,L,'m','r')
        if t>1.3:
            box(40,540,784,160,20,H)
            text('ESTIMATED FINISH RANGE',70,592,24,L,'m')
            text('Thursday to Monday',70,660,52,P,'b','l',700,e(t,1.3,.4))
    else:
        u=t-2.9
        cols=(('OPEN',('Signed packages','Field trial'),L),('IN PROGRESS',('Relay docs','Change review'),A),('DONE',('Alerts','Pins and tags'),M))
        for i,(h,items,col) in enumerate(cols):
            x=36+i*266
            box(x,110,250,600,18,H)
            text(h,x+20,152,22,col,'m','l',210)
            for j,s in enumerate(items):
                if i==1 and j==1:continue
                box(x+14,180+j*112,222,92,14,P);text(s,x+30,236+j*112,24,I,'b','l',190)
            if i==2:
                if u>1.1:box(x+14,180+2*112,222,92,14,P,0,out(u,1.1,.3));text('Change review',x+30,236+224,24,I,'b','l',190,e(u,1.1,.3))
        f=out(u,.4,.8)
        if u<1.2:
            box(36+266+14+266*f,180+112+112*f,222,92,14,P)
            text('Change review',36+266+30+266*f,236+112+112*f,24,I,'b','l',190)
            pointer(36+266+180+266*f,250+112+112*f,-1)
    done()


def usage(t):
    frame(t,'07 / USAGE                                       STAGED USAGE PAGE',D)
    title('Tokens and cost',112,318,104,t,P,770)
    title('across agents.',112,432,104,t-.16,M,770)
    note('Read from local records. Off until you turn it on.',122,640,t-.8,48,M,-.05,780)
    cmd(122,740,'pigeon usage on',t-1.1,True)
    card(930,160,860,760,t,P,-.015)
    for i,s in enumerate(('TODAY','LAST 7 DAYS')):pill(36+i*200,34,s,i==(1 if t>3.2 else 0),184,False)
    rows=(('Claude Code',.86,'$4.10',B),('Codex',.52,'$2.35',G),('Antigravity',.31,'$1.20',A),('OpenCode',.18,'$0.64',R))
    k=1.6 if t>3.2 else 1
    for i,(n,f,cost,col) in enumerate(rows):
        a=.35+i*.18
        if t<a:continue
        yy=118+i*96;q=out(t,a,1)
        text(n,40,yy+30,30,I,'b','l',230)
        box(270,yy+4,400,32,16,F);box(270,yy+4,400*f*q,32,16,col)
        c2=cost if k==1 else '$'+format(float(cost[1:])*4.6,'.2f')
        text(c2,822,yy+30,28,I,'m','r')
    if t>1.8:
        text('LIMITS',40,540,22,B,'m')
        for i,(n,f) in enumerate((('5-hour block',.64),('Weekly',.31))):
            yy=568+i*76;q=out(t,1.9+i*.2,1)
            text(n,40,yy+32,26,I,'r','l',220)
            box(270,yy+8,400,28,14,F);box(270,yy+8,400*f*q,28,14,I)
            text(f'{round(f*q*100)}%',822,yy+32,26,I,'m','r')
    text('Estimated at API list prices. Fictional figures.',40,738,20,B,'m','l',760,e(t,2.2,.4))
    done()


def desktop(t):
    frame(t,'08 / DESKTOP                                     STAGED WINDOW',L)
    headline(t,('Every page,','one window.'),y=318,size=110)
    note('An embedded terminal, or your own.',122,640,t-.8,60,G,-.05,800)
    if t>1.2:
        for i,s in enumerate(('Ctrl','`')):
            q=bounce(t,1.2+i*.12,.4);group(140+i*150,780,0,q);box(0,-40,130 if i==0 else 80,80,16,P);box(0,-40,130 if i==0 else 80,80,16,I,4);text(s,(65 if i==0 else 40),14,34,I,'m','c');done()
    card(930,150,860,780,t,P,.01)
    box(0,0,860,56,24,I);dot(36,28,8,R);dot(62,28,8,A);dot(88,28,8,M)
    pages=('Agents','Board','Usage','Requests','Settings','Help')
    sel=min(5,int(max(0,t-.6)/.45))
    for i,s in enumerate(pages):
        if i==sel:box(18,82+i*64,200,52,14,L)
        text(s,40,117+i*64,28,I,'b' if i==sel else 'r','l',160)
    line(236,72,236,760,L,3)
    # Simple page sketch on the right
    for j in range(4):box(262,90+j*70,560,52,14,F)
    text(pages[sel].upper(),282,124,24,B,'m','l',300)
    if t>2.9:
        q=out(t,2.9,.5)
        box(236,780-390*q,624,390*q,0,D)
        if q>.9:
            text('zsh · ~/pigeon',262,440,20,L,'m')
            phrase='pigeon watch'
            cut=round(len(phrase)*sat((t-3.3)/.6))
            text('$ '+phrase[:cut],262,500,26,M,'m')
            if t>4.0:text('Hazel Egret   needs you   $1.84',262,550,22,P,'m','l',560)
            if t>4.2:text('Docs bot      working     $0.42',262,592,22,P,'m','l',560)
            if t>4.4:text('Sva crew      your turn   $0.91',262,634,22,P,'m','l',560)
    done()


def rooms(t):
    frame(t,'09 / ROOMS                                       STAGED ROOM')
    headline(t,('Rooms for','your team.'),y=318,size=110)
    note('Signed admission. The host approves each member.',122,640,t-.8,50,G,-.05,780)
    if t>1.2:tag(122,760,'ONE-USE INVITES',L,I,280)
    if t>1.4:tag(420,760,'24-HOUR EXPIRY',A,I,260)
    card(930,150,860,780,t,D,.015)
    box(0,0,230,780,24,H)
    text('LAUNCH ROOM',28,60,22,L,'m')
    chans=(('# frontend',3),('# integration',1),('# demo',0))
    for i,(s,n) in enumerate(chans):
        text(s,28,130+i*58,28,P,'b' if i==0 else 'r','l',150)
        if n and t<4.2:dot(200,121+i*58,15,R);text(str(n),200,130+i*58,20,P,'b','c')
    if t<2.4:
        q=out(t,.5,.5)
        group(262,60+60*(1-q))
        box(0,0,566,250,20,P)
        text('Mira asks to join',30,64,36,I,'b','l',500)
        text('From a one-use invite, just now.',30,112,22,B,'m','l',510)
        text('Confirm it’s her another way first.',30,170,28,I,'r','l',500)
        box(330,180,206,52,18,M);text('APPROVE',433,215,23,I,'m','c')
        done()
        if t>1.6:pointer(470,330,t-2.1)
    else:
        u=t-2.4
        msgs=(('Ana','Pinned: demo check-in at 4',L,True),('Mira','Route is behind the flag.',M,False),('Ana','Testing it now.',L,False))
        for i,(who,s,col,pin) in enumerate(msgs):
            if u<i*.3:continue
            q=out(u,i*.3,.4);yy=130+i*124
            group(262,yy+30*(1-q))
            dot(30,36,24,col);text(who[0],30,46,26,I,'b','c')
            text(who,72,30,24,L,'m');text(s,72,72,30,P,'r','l',480)
            if pin:star(540,30,16,A)
            done()
        if u>1.2:
            box(262,560,566,60,18,H)
            phrase='route'
            cut=round(len(phrase)*sat((u-1.3)/.4))
            text('Search: '+phrase[:cut],286,600,26,P,'m')
            if u>2:text('2 messages, 1 note',286,668,24,M,'m','l',500,e(u,2,.3))
    done()


def ask(t):
    frame(t,'10 / ASK A TEAMMATE’S PIGEON                     FLOW ILLUSTRATION',L)
    headline(t,('Ask a teammate’s','pigeon.'),y=318,size=96,width=770)
    note('She approves. The room sees a labeled reply.',122,640,t-.8,52,G,-.05,780)
    if t>1.3:
        q=out(t,1.3,.5)
        box(122,740,700,110,20,P,0,q);box(122,740,700,110,20,I,3,q)
        text('Questions that look like they ask for secrets',146,786,24,I,'r','l',650,q)
        text('go to the owner, not a model.',146,826,24,I,'r','l',650,q)
    card(930,160,860,760,t,D,-.02)
    tag(36,34,'OWNER ONLY',M,I,210)
    text('Request from # integration',36,140,40,P,'b','l',780)
    text('@Mira is the route ready to test?',36,196,32,L,'r','l',780)
    if t>.9:
        box(36,236,788,206,18,H)
        text('Private draft',62,292,28,M)
        text('Ready behind the settings flag.',62,352,34,P,'r','l',740)
        tag(62,374,'READ-ONLY GIT · 3 COMMITS',L,I,400)
    if t>1.8:
        tag(36,474,'DECLINE',H,P,174)
        tag(226,474,'EDIT + APPROVE',M,I,306)
    if t>2.3:
        f=e(t,2.3,.6);pointer(mix(650,420,f),mix(600,505,f),t-2.9)
    if t>3.1:
        q=out(t,3.1,.5)
        group(36,560+60*(1-q))
        box(0,0,788,150,18,P)
        tag(24,22,'PIGEON · FOR MIRA',B,P,290)
        text('Ready behind the settings flag.',26,118,32,I,'r','l',740)
        done()
        if t>3.6:check(760,620,.8,t-3.6,M)
    done()


def offline(t):
    frame(t,'11 / RESILIENT ROOMS                   ILLUSTRATED ROUTES, NOT A FIELD TEST',D)
    globe(1390,540,400,.6+t*.3,t,True,False)
    title('Keeps talking',112,318,104,t,P,820)
    title('when the host sleeps.',112,430,80,t-.16,M,780)
    note('Members talk directly for up to an hour.',122,620,t-.8,54,M,-.05,800)
    host=(1250,330);peers=((1520,460),(1330,700),(1580,700))
    asleep=t>1.4
    for p in peers:
        q=out(t,.3,.6)
        if not asleep:route(arcpts(host,p,60,40),q,P,3,True,.6)
    if asleep:
        for i,(a,b) in enumerate(((0,1),(1,2),(0,2))):
            route(arcpts(peers[a],peers[b],50,40),out(t,1.6+i*.2,.6),A,4,True,.9)
    dot(*host,26,H if asleep else R);dot(*host,26,P,4)
    text('HOST ASLEEP' if asleep else 'HOST',host[0],host[1]-44,22,P,'m','c')
    for p in peers:dot(*p,20,M);dot(*p,20,P,4)
    for i,s in enumerate(('SELF-HOSTED RELAYS','RELAY-ONLY ROOMS')):
        if t>2.4+i*.3:tag(122+i*360,760,s,(L,A)[i],I,(330,300)[i])


def teamboard(t):
    frame(t,'12 / TEAM BOARD                                  STAGED TEAM BOARD')
    headline(t,('Share progress,','not your notes.'),y=318,size=104,width=780)
    note('Counts first. Titles are a second opt-in.',122,640,t-.8,54,G,-.05,800)
    cmd(122,740,'pigeon board team ROOM share counts',t-1.1,w=640)
    card(930,170,860,720,t,D,.015)
    for i,s in enumerate(('COUNTS','TITLES')):pill(36+i*190,34,s,i==0,174)
    for i,(who,done_,total,col) in enumerate((('You',7,12,M),('Mira',5,9,L),('Ana',3,8,A))):
        a=.4+i*.25
        if t<a:continue
        yy=120+i*176;q=out(t,a,1)
        box(36,yy,788,150,18,H)
        dot(86,yy+75,32,col);text(who[0],86,yy+87,32,I,'b','c')
        text(who,140,yy+60,34,P,'b','l',220)
        text('Release goals',140,yy+104,22,L,'m','l',260)
        box(380,yy+58,270,34,17,I);box(380,yy+58,270*done_/total*q,34,17,col)
        text(f'{round(done_*q)} / {total}',800,yy+86,30,P,'m','r')
    done()


def rules(t):
    frame(t,'13 / YOUR RULES                                  STAGED SETTINGS',D)
    title('You decide how far',112,280,96,t,P,1100)
    title('your pigeon goes.',112,388,96,t-.18,P,1100)
    levels=(('ASK','You start and send.',L),('DRAFT','It drafts. You send.',M),('AUTO','Sends inside your rules.',A))
    pick=0 if t<2.4 else (1 if t<3.8 else 2)
    for i,(lvl,what,col) in enumerate(levels):
        a=.4+i*.25
        if t<a:continue
        card(112+i*560,470,520,180,t-a,H,(-.03,.02,-.02)[i])
        box(28,26,150,50,18,col if i==pick else I)
        text(lvl,103,61,28,I if i==pick else P,'m','c',130)
        text(what,30,140,36,P,'b','l',460)
        done()
    if 1.9<t<2.6:pointer(330,560,t-2.4)
    if 3.3<t<4.0:pointer(890,560,t-3.8)
    carrier(1580+40*sin(t*.8),250+18*sin(t*2),1.3,t,.08)
    names=('CLAUDE CODE','CODEX','OPENCODE','ANTIGRAVITY','+ 17 MORE OVER ACP')
    x=112
    for i,n in enumerate(names):
        if t<1+i*.12:break
        w=28+len(n)*17
        tag(x,720,n,M if i<4 else A,I,w);x+=w+18
    note('Every room starts at ask. Every provider starts approval-only.',118,900,t-1.9,52,M,-.03,1500)


def install(t):
    frame(t,'14 / INSTALL AND UPDATE                          STAGED TERMINAL',L)
    headline(t,('Install once.','Stay current.'),y=318,size=110)
    note('A quiet hint when a new release is out.',122,640,t-.8,56,G,-.05,800)
    plats=('LINUX X64','LINUX ARM64','MACOS APPLE SILICON','MACOS INTEL')
    x=122;y=750
    for i,s in enumerate(plats):
        if t<1.2+i*.15:break
        w=28+len(s)*15
        if x+w>880:x=122;y+=66
        tag(x,y,s,P,I,w);x+=w+14
    card(930,180,860,700,t,D,-.015)
    box(0,0,860,56,24,H);text('terminal',430,38,22,L,'m','c')
    lines=(('$ python3 install.py desktop --from-dir . --launch',M,.5),
           ('# package checked against its SHA-256 sum',L,1.5),('Installed desktop. Run ~/.local/bin/pigeon-desktop',P,1.8),
           ('$ pigeon update',M,2.6),('Pigeon 0.9.0 is already up to date.',P,3.5))
    for i,(s,col,a) in enumerate(lines):
        if t<a:continue
        s2=s[:round(len(s)*sat((t-a)/.8))] if s.startswith('$') else s
        text(s2,36,130+i*90,24,col,'m','l',790)
    if t>3.6:check(790,480,.7,t-3.6,M)
    done()


def outro(t):
    frame(t,'PIGEON / 0.9 CANDIDATE',D)
    globe(1480,542,367,.48+t*.24,t,True)
    p=arcpts((1885,814),(1480,530),211,128)
    q=out(t,0,1.8);x,y=route(p,q,P,4,True)
    carrier(x,y,1.96,t,.15*sin(t))
    title('Pigeon',138,470,245,t,P,890)
    note('Your agents, your board, your team’s pigeons.',148,640,t-.63,64,M,-.035,900)
    text('moneytosms.github.io/pigeon/',150,800,43,P,'m','l',975,e(t,.81,.48))
    text('Illustrated tour · Fictional data · Field trials pending.',150,951,28,L,'r','l',1050,e(t,1.05,.5))
    if t>DURATION-CUTS[-1][0]-.6:ink(D,e(t,DURATION-CUTS[-1][0]-.6,.5));d.c.paint()


SCENES=[(opener,D),(watch,P),(alerts,L),(control,P),(changes,D),(costs,L),(board,P),(usage,D),
        (desktop,L),(rooms,P),(ask,L),(offline,D),(teamboard,P),(rules,D),(install,L),(outro,D)]
LENGTHS=[4.6,6.4,5.0,6.4,6.0,5.4,6.4,5.6,5.6,6.4,5.6,5.0,5.0,6.0,5.4,7.0]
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
    times=[float(x) for x in sys.argv[1:]] or [s+2.6 for s,_,_ in CUTS]+[s+4.6 for s,_,_ in CUTS]
    times=sorted(times)
    cols=4;rows=(len(times)+cols-1)//cols
    sheet=Image.new('RGB',(cols*480,rows*270))
    for n,t in enumerate(times):
        im=draw(t)
        pic=Image.frombytes('RGB',(1920,1080),im.get_data(),'raw','BGRX').resize((480,270),Image.Resampling.LANCZOS)
        ImageDraw.Draw(pic).text((6,5),f'{t:.1f}',fill='red')
        sheet.paste(pic,((n%cols)*480,(n//cols)*270))
    sheet.save('../tour-proof.jpg',quality=90)
    print(DURATION,len(times))
