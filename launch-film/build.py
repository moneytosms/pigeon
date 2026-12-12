"""Rebuild from embedded vectors, screen crops and the original procedural score."""
from pathlib import Path
import os, sys, subprocess, shutil, tempfile
from PIL import Image
def main():
 out=Path(sys.argv[1] if len(sys.argv)>1 else 'out').resolve()
 out.mkdir(parents=True,exist_ok=True)
 root=Path(__file__).resolve().parent
 with tempfile.TemporaryDirectory(prefix='pigeon-film-') as tmp:
  os.environ['XDG_CACHE_HOME']=tmp
  from film import draw,FRAMES,FPS
  from score import music
  music(Path(tmp)/'score.wav')
  frame=draw(8.7)
  Image.frombytes('RGB',(1920,1080),frame.get_data(),'raw','BGRX').save(out/'launch.jpg',quality=93,optimize=True)
  shutil.copyfile(root/'captions.vtt',out/'launch.vtt')
  dest=Path(tmp)/'launch.mp4'
  args=['ffmpeg','-nostdin','-hide_banner','-loglevel','error','-f','rawvideo','-s','1920x1080','-pixel_format','bgr0','-framerate',str(FPS),'-i','pipe:0','-i',str(Path(tmp)/'score.wav'),'-map','0:v','-map','1:a','-c:v','libx264','-pix_fmt','yuv420p','-vf','scale=out_color_matrix=bt709','-colorspace','bt709','-color_primaries','bt709','-color_trc','bt709','-preset','veryfast','-threads','4','-crf','17','-g','60','-c:a','aac','-b:a','192k','-movflags','+faststart','-metadata','title=Pigeon 0.9 | One quick question',str(dest)]
  with subprocess.Popen(args,stdin=subprocess.PIPE) as ff:
   for i in range(FRAMES):
    surface=draw(i/FPS);ff.stdin.write(surface.get_data())
    if i%180==0:print('Rendered',i,'of',FRAMES,flush=True)
   ff.stdin.close()
   if ff.wait():raise RuntimeError('FFmpeg encode failed')
  subprocess.run(['ffmpeg','-v','error','-xerror','-i',str(dest),'-map','0','-f','null','-'],check=True)
  shutil.copyfile(dest,out/'launch.mp4')
  print('Verified audio and video decode:',out/'launch.mp4')
if __name__=='__main__':main()
