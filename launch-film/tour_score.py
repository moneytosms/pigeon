"""Feature tour: an original 120 bpm cue in the launch score's voice, with app foley. No samples."""
import numpy as np, wave
from tour import DURATION, CUTS
S=48000; T=DURATION; PI=2*np.pi
def music(dest):
 rng=np.random.default_rng(461207);track=np.zeros((int(S*T),2),dtype=np.float32)
 def put(t,x,gain=1,pan=0):
  i=int(t*S);j=min(i+len(x),len(track));a=max(0,-i);i=max(i,0)
  if j<=i:return
  sig=x[a:a+j-i]*gain
  track[i:j,0]+=sig*np.sqrt((1-pan)/2);track[i:j,1]+=sig*np.sqrt((1+pan)/2)
 def ts(d):return np.arange(int(d*S))/S
 def tone(t,n,d,g,pan=0,m='key'):
  x=ts(d);f=440*2**((n-69)/12);p=PI*f*x
  if m=='pad':
   y=((np.sin(p)+np.sin(p*.997+1.2)+np.sin(p*1.002+.8))*.42+.16*np.sin(p*2.002)+.06*np.sin(3*p))*(1-np.exp(-x*4))*np.minimum(1,(d-x)*1.9)
  elif m=='cello':
   y=(np.sin(p+.12*np.sin(x*30))+.35*np.sin(2*p+.1*np.sin(x*30))+.15*np.sin(p*3))*np.minimum(1,x*9)*np.minimum(1,(d-x)*5)
  elif m=='bass':
   y=(np.sin(p)+.2*np.sin(2*p)+.07*np.sin(3*p))*np.exp(-2*x/d)*np.minimum(1,x*170)*np.minimum(1,(d-x)*20)
  else:
   y=(np.sin(p+.17*np.sin(p*2)*np.exp(-x*13))+.47*np.sin(2.002*p)*np.exp(-x*4)+.15*np.sin(3.004*p)*np.exp(-x*7)+.04*np.sin(5.01*p)*np.exp(-x*22))*np.exp(-4.1*x/d)*np.minimum(1,x*430)*np.minimum(1,(d-x)*18)
  put(t,y,g,pan)
 def dr(t,g=1):
  x=ts(.49);p=PI*(49*x+1.76*(1-np.exp(-x*44)));b=np.sin(p)*np.exp(-10*x)+.11*np.sin(p*2)*np.exp(-8*x)+rng.normal(size=len(x))*.2*np.exp(-160*x)
  put(t,b*np.minimum(1,x*1250),g*.46)
 def rush(t,d,g,pan=0):
  x=ts(d);n=rng.standard_normal(len(x));m=np.convolve(n,np.ones(27)/27,'same');y=m*np.sin(x*np.pi/d)**2
  put(t,y,g,pan)
 def click(t,g=.1,pan=0,pitch=1000):
  x=ts(.094);pulse=np.exp(-112*x)*(np.sin(PI*pitch*x)+.6*np.sin(PI*pitch*1.6*x)+rng.normal(size=len(x))*.51)
  put(t,pulse,g,pan)
 def clap(t,g):
  x=ts(.225);n=rng.normal(size=len(x));n=n-np.roll(n,3);put(t,(n*.25*np.exp(-30*x)+np.sin(PI*174*x)*np.exp(-21*x)*.28),g)
 def chirp(t,g=.12):
  # Two rising notes, like a small bird: a nod to the app's agent alert.
  for k,(a,b) in enumerate(((2300,3300),(2700,3900))):
   x=ts(.11);f=a+(b-a)*x/.11;y=np.sin(PI*np.cumsum(f)/S)*np.sin(np.pi*x/.11)
   put(t+k*.14,y,g,.3)
 def typing(t,n,gap=.065,pan=.25):
  for j in range(n):click(t+j*gap*(1+.3*rng.random()),.06,pan,700+300*rng.random())
 cut={fn.__name__:at for at,fn,_ in CUTS}
 chords=[(38,57,60,64,65),(34,53,57,60,62),(41,57,60,64,67),(36,55,59,62,64),(43,58,62,65,69),(38,57,60,64,65),(34,53,57,60,65),(36,55,59,62,67),
         (41,57,60,64,69),(40,55,59,62,67),(38,57,60,64,69),(34,53,57,60,65),(43,58,62,65,70),(36,55,59,62,64),(33,52,57,60,64),(36,55,60,64,67)]
 bars=int((T-.2)//2)
 quiet_until=cut['watch']; tail=cut['outro']+1.2
 for bar in range(bars):
  start=.2+bar*2;ch=chords[bar%len(chords)]
  soft=start<quiet_until or start>tail
  for i,n in enumerate(ch[1:]):tone(start+.027*i,n,2.77,.03 if soft else .066,(i-1.5)*.43,'pad')
  tone(start,ch[0],1.98,.08 if soft else .13,-.05,'cello')
  if soft:continue
  tone(start,ch[0]-12,1.6,.18,0,'bass')
  busy=bar%4 in (2,3)
  pattern=[(0,3),(.25,2),(.5,1),(.875,4),(1,3),(1.25,2),(1.75,1)] if busy else [(0,2),(.375,3),(.75,4),(1.25,2),(1.5,1)]
  for j,(dt,idx) in enumerate(pattern):tone(start+dt,ch[idx]+(12 if (j+bar)%3==0 else 0),.58,.074+(.03 if j==0 else 0),.55*np.sin(j+bar*.83))
  for j in range(8):click(start+j*.25,.014 if j%2 else .026,(-1)**j*.3,3500+300*rng.random())
  dr(start,.6);dr(start+(1 if bar%2==0 else 1.25),.4)
  clap(start+.5,.24);clap(start+1.5,.3)
 # A short motif on every new feature, rising through the tour.
 motifs=[[69,72,67],[72,76,79],[74,77,81],[72,74,79],[76,79,84],[74,77,81],[72,76,79,84],[69,72,76],
         [71,74,79],[72,76,79],[74,79,83],[65,69,72,76],[72,74,79],[74,77,81,84],[72,76,79],[65,69,72,76,79]]
 for (at,fn,_),notes in zip(CUTS,motifs):
  for j,n in enumerate(notes):tone(at+[0,.375,.75,1.48,2.12][j],n,1.95,.125 if j==0 else .105,.46*np.sin(1.2*j+.2))
  if at>0:rush(at-.34,.69,.25,-.28);rush(at-.15,.61,.15,.44);dr(at,.8)
 # Foley, timed to the drawn actions.
 chirp(cut['alerts']+1.0);chirp(cut['alerts']+2.6,.07)
 for dt in (1.4,2.9,4.7):click(cut['control']+dt,.2,.2,1214)
 typing(cut['control']+2.95,22,.04)
 typing(cut['changes']+2.7,20,.045)
 click(cut['changes']+4.2,.2,.2,1214);tone(cut['changes']+4.3,84,.46,.07,.34)
 for k in range(6):click(cut['desktop']+.6+k*.45,.06,-.2,1500)
 typing(cut['desktop']+3.3,12,.05,-.2)
 click(cut['rooms']+2.1,.2,.2,1214);typing(cut['rooms']+3.7,5,.08)
 click(cut['ask']+2.9,.2,.2,1214);tone(cut['ask']+3.62,84,.46,.075,.34)
 for dt in (2.4,3.8):click(cut['rules']+dt,.2,.2,1214)
 typing(cut['install']+.5,40,.02,-.15);typing(cut['install']+2.6,15,.05,-.15);tone(cut['install']+3.62,84,.46,.07,.34)
 for j in range(6):tone(cut['outro']+2.6+j*.168,[41,48,53,60,65,69][j],4.37,.14,.20*(j-2))
 for delay,volume in [(.11,.082),(.233,.109),(.371,.07),(.49,.054),(.707,.05)]:
  n=int(S*delay);track[n:]+=volume*track[:-n,::-1]
 track=np.tanh(track*1.2);track*=.84/max(.01,np.max(np.abs(track)));track*=np.clip((T-ts(T))/1.73,0,1)[:,None]
 with wave.open(str(dest),'wb') as w:
  w.setparams((2,2,S,0,'NONE','not compressed'));w.writeframes((track*32767).astype('<i2').tobytes())
if __name__=='__main__':music('../tour-score.wav')
