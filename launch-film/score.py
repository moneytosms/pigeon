"""Night shift: original 120 bpm chamber/electronic score and foley. No samples."""
from pathlib import Path
import numpy as np, wave
from film import DURATION
S=48000; T=DURATION; PI=2*np.pi
def music(dest):
 rng=np.random.default_rng(973819);track=np.zeros((int(S*T),2),dtype=np.float32)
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
  x=ts(d);n=rng.standard_normal(len(x));m=np.convolve(n,np.ones(27)/27,'same');y=m*np.sin(x*pi/d)**2
  put(t,y,g,pan)
 def click(t,g=.1,pan=0,pitch=1000):
  x=ts(.094);pulse=np.exp(-112*x)*(np.sin(PI*pitch*x)+.6*np.sin(PI*pitch*1.6*x)+rng.normal(size=len(x))*.51)
  put(t,pulse,g,pan)
 def clap(t,g):
  x=ts(.225);n=rng.normal(size=len(x));n=n-np.roll(n,3);put(t,(n*.25*np.exp(-30*x)+np.sin(PI*174*x)*np.exp(-21*x)*.28),g)
 from math import pi
 # Tempo grid anchored to scene cuts. Changes in register and density every two bars.
 chords=[(38,57,60,64,65),(34,53,57,60,62),(41,57,60,64,67),(36,55,59,62,64),(43,58,62,65,69),(38,57,60,64,65),(34,53,57,60,65),(36,55,59,62,67),(41,57,60,64,69),(40,55,59,62,67),(38,57,60,64,69),(34,53,57,60,65),(43,58,62,65,70),(36,55,59,62,64),(38,57,60,64,65),(41,57,60,64,67),(34,53,57,60,65),(36,55,60,64,67),(43,58,62,65,69),(38,57,60,64,65),(34,53,57,60,65),(33,52,57,60,64),(41,57,60,64,69),(36,55,59,62,67),(38,57,60,64,65),(34,53,57,60,65),(36,55,60,64,67),(41,57,60,64,69),(41,57,60,67,72)]
 # Bars 16-23 are the agent watch, board and rules scenes; the rest follows the original 24-bar cue.
 order=list(range(16))+[3,11,12,13,17,18,14,15]+list(range(16,24))
 for bar,src in enumerate(order):
  ch=chords[src];start=.2+bar*2
  for i,n in enumerate(ch[1:]):tone(start+.027*i,n,2.77,.07 if src not in (0,1,14,15,23,24) else .026,(i-1.5)*.43,'pad')
  tone(start,ch[0],1.98,.14 if src>1 else .085,-.05,'cello')
  if src in (0,1,2,7,10,14,15,23,24,27,28):continue
  tone(start,ch[0]-12,1.6,.19,0,'bass')
  pattern=[(0,2),(.375,3),(.75,4),(1.25,2),(1.5,1)] if src%3==0 else [(0,1),(.5,3),(.75,2),(1.5,4)]
  if src in (11,12,13,16,17,18,19,20,21):pattern=[(0,3),(.25,2),(.50,1),(.875,4),(1,3),(1.25,2),(1.75,1)]
  for j,(dt,idx) in enumerate(pattern):tone(start+dt,ch[idx]+(12 if (j+src)%3==0 else 0),.58,.082+(.036 if j==0 else 0),.55*np.sin(j+src*.83))
  for j in range(8):
   if src<8 and j%2:continue
   click(start+j*.25,.016 if j%2 else .029,(-1)**j*.3,3500+300*rng.random())
  if src not in (4,9,22,26):
   dr(start,.64)
   dr(start+(1 if src%2==0 else 1.25),.42)
   clap(start+.5,.27);clap(start+1.5,.33)
 # A four-note question, answered up an octave after approval.
 for at,notes in [(0,[69,72,67]),(4,[74,77,81,79]),(8.3,[72,74,69]),(12.9,[65,69,72,76]),(16.4,[67,71,74]),(22,[72,76,79,84]),(27.3,[74,77,81,86]),(32,[69,72,76]),(37.3,[72,74,79]),(42.6,[74,77,81,84]),(48,[72,76,79]),(53.4,[65,69,72,76,79]),(59,[81,79,77])]:
  for j,n in enumerate(notes):
   tone(at+[0,.375,.75,1.48,2.12][j],n,1.95,.135 if j==0 else .115,.46*np.sin(1.2*j+.2))
 for t in [4,8.3,12.9,16.4,22,27.3,32,37.3,42.6,48,53.4]:
  rush(t-.34,.69,.27,-.28);rush(t-.15,.61,.16,.44);dr(t,.83)
 for t in [.04,1.04,2.04,3.04]:click(t,.22,-.12,1382);click(t+.035,.1,.11,949)
 for j in range(21):click(8.78+j*.071,.081,-.31+(.4*j/21),690+107*rng.random())
 for t in [10.42,19.43,22.15,29.02]:
  click(t,.23,.2,1214);tone(t+.04,84,.46,.075,.34)
 for j in range(6):tone(56.2+j*.168,[41,48,53,60,65,69][j],4.37,.14,.20*(j-2))
 # Cross-channel room reflections, soft saturation, safe peaks, and final tail.
 for delay,volume in [(.11,.082),(.233,.109),(.371,.07),(.49,.054),(.707,.05)]:
  n=int(S*delay);track[n:]+=volume*track[:-n,::-1]
 track=np.tanh(track*1.2);track*=.84/max(.01,np.max(np.abs(track)));track*=np.clip((T-ts(T))/1.73,0,1)[:,None]
 with wave.open(str(dest),'wb') as w:
  w.setparams((2,2,S,0,'NONE','not compressed'));w.writeframes((track*32767).astype('<i2').tobytes())
if __name__=='__main__':music('../score.wav')
