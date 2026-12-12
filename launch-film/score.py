"""Night shift: original 120 bpm chamber/electronic score and foley. No samples."""
from pathlib import Path
import numpy as np, wave
S=48000; T=58.2; PI=2*np.pi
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
 for bar,ch in enumerate(chords):
  start=.2+bar*2
  for i,n in enumerate(ch[1:]):tone(start+.027*i,n,2.77,.07 if bar not in (0,1,14,15,23,24) else .026,(i-1.5)*.43,'pad')
  tone(start,ch[0],1.98,.14 if bar>1 else .085,-.05,'cello')
  if bar in (0,1,2,7,10,14,15,23,24,27,28):continue
  tone(start,ch[0]-12,1.6,.19,0,'bass')
  pattern=[(0,2),(.375,3),(.75,4),(1.25,2),(1.5,1)] if bar%3==0 else [(0,1),(.5,3),(.75,2),(1.5,4)]
  if bar in (11,12,13,16,17,18,19,20,21):pattern=[(0,3),(.25,2),(.50,1),(.875,4),(1,3),(1.25,2),(1.75,1)]
  for j,(dt,idx) in enumerate(pattern):tone(start+dt,ch[idx]+(12 if (j+bar)%3==0 else 0),.58,.082+(.036 if j==0 else 0),.55*np.sin(j+bar*.83))
  for j in range(8):
   if bar<8 and j%2:continue
   click(start+j*.25,.016 if j%2 else .029,(-1)**j*.3,3500+300*rng.random())
  if bar not in (4,9,22,26):
   dr(start,.64)
   dr(start+(1 if bar%2==0 else 1.25),.42)
   clap(start+.5,.27);clap(start+1.5,.33)
 # A four-note question, answered up an octave after approval.
 for at,notes in [(0,[69,72,67]),(5.2,[74,77,81,79,76]),(8.2,[72,74,69]),(12.2,[65,69,72,76]),(17.2,[67,71,74]),(20.7,[77,81,84]),(23.2,[74,77,81,86,84]),(26.2,[81,77,74,72]),(30.2,[69,72,67]),(36.25,[72,76,79,84]),(40.2,[69,64,67]),(46.2,[72,69,65]),(51.2,[65,69,72,76,79]),(54.2,[81,79,77])]:
  for j,n in enumerate(notes):
   tone(at+[0,.375,.75,1.48,2.12][j],n,1.95,.135 if j==0 else .115,.46*np.sin(1.2*j+.2))
 for t in [4.65,11.66,16.64,22.67,29.65,39.67,45.67,50.62]:
  rush(t-.25,.83,.26,-.28);rush(t+.02,.61,.19,.44)
 for t in [5.2,12.2,17.2,20.62,23.2,30.2,38.05,40.2,46.2,49.16,51.2,53.2]:dr(t,1.01)
 for t in [.04,1.04,2.04,3.04,4.04]:click(t,.22,-.12,1382);click(t+.035,.1,.11,949)
 for t in [2.15,2.49,2.83,3.17]:rush(t-.1,.29,.36);click(t+.12,.18,.3,810)
 for t in [15.31,20.55,31,32.45,34.38,36.23,37.83,49.03]:
  click(t,.23,.2,1214);tone(t+.04,84,.46,.075,.34)
 for t in [20.65,38,49.13]:clap(t,.96);rush(t,.21,.38)
 for j in range(15):click(40.78+j*.059,.081,-.31+(.4*j/15),690+107*rng.random())
 for j in range(6):tone(53.38+j*.168,[41,48,53,60,65,69][j],4.37,.14,.20*(j-2))
 # Cross-channel room reflections, soft saturation, safe peaks, and final tail.
 for delay,volume in [(.11,.082),(.233,.109),(.371,.07),(.49,.054),(.707,.05)]:
  n=int(S*delay);track[n:]+=volume*track[:-n,::-1]
 track=np.tanh(track*1.2);track*=.84/max(.01,np.max(np.abs(track)));track*=np.clip((T-ts(T))/1.73,0,1)[:,None]
 with wave.open(str(dest),'wb') as w:
  w.setparams((2,2,S,0,'NONE','not compressed'));w.writeframes((track*32767).astype('<i2').tobytes())
if __name__=='__main__':music('../score.wav')
