"""Rebuild from embedded vectors, screen crops and the original procedural scores.

Usage: build.py OUT [launch] [tour]   (both films when none is named)
"""
from pathlib import Path
import importlib, os, sys, subprocess, shutil, tempfile
from PIL import Image

# name: (scenes module, score module, captions, title, poster time)
FILMS={
 'launch':('film','score','captions.vtt','Pigeon | One quick question',57.9),
 'tour':('tour','tour_score','tour.vtt','Pigeon | Feature tour',3.0),
}


def build(name,out,root):
 scenes,score,captions,title,poster=FILMS[name]
 with tempfile.TemporaryDirectory(prefix=f'pigeon-{name}-') as tmp:
  os.environ['XDG_CACHE_HOME']=tmp
  mod=importlib.import_module(scenes);draw,FRAMES,FPS=mod.draw,mod.FRAMES,mod.FPS
  importlib.import_module(score).music(Path(tmp)/'score.wav')
  frame=draw(poster)
  Image.frombytes('RGB',(1920,1080),frame.get_data(),'raw','BGRX').save(out/f'{name}.jpg',quality=93,optimize=True)
  shutil.copyfile(root/captions,out/f'{name}.vtt')
  dest=Path(tmp)/f'{name}.mp4'
  args=['ffmpeg','-nostdin','-hide_banner','-loglevel','error','-f','rawvideo','-s','1920x1080','-pixel_format','bgr0','-framerate',str(FPS),'-i','pipe:0','-i',str(Path(tmp)/'score.wav'),'-map','0:v','-map','1:a','-c:v','libx264','-pix_fmt','yuv420p','-vf','scale=out_color_matrix=bt709','-colorspace','bt709','-color_primaries','bt709','-color_trc','bt709','-preset','veryfast','-threads','4','-crf','17','-g','60','-c:a','aac','-b:a','192k','-movflags','+faststart','-metadata',f'title={title}',str(dest)]
  with subprocess.Popen(args,stdin=subprocess.PIPE) as ff:
   for i in range(FRAMES):
    surface=draw(i/FPS);ff.stdin.write(surface.get_data())
    if i%180==0:print(name,'rendered',i,'of',FRAMES,flush=True)
   ff.stdin.close()
   if ff.wait():raise RuntimeError('FFmpeg encode failed')
  subprocess.run(['ffmpeg','-v','error','-xerror','-i',str(dest),'-map','0','-f','null','-'],check=True)
  shutil.copyfile(dest,out/f'{name}.mp4')
  print('Verified audio and video decode:',out/f'{name}.mp4')


def main():
 out=Path(sys.argv[1] if len(sys.argv)>1 else 'out').resolve()
 out.mkdir(parents=True,exist_ok=True)
 root=Path(__file__).resolve().parent
 sys.path.insert(0,str(root))
 names=sys.argv[2:] or list(FILMS)
 for name in names:
  if name not in FILMS:raise SystemExit(f'unknown film {name}; choose from {", ".join(FILMS)}')
  build(name,out,root)


if __name__=='__main__':main()
