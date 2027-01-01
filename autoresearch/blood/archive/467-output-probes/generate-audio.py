from pathlib import Path
import subprocess as sp,sys,os,random,array
base=Path(__file__).parent.resolve()
ffmpeg=os.environ['REDUX_TEST_FFMPEG']
def run(args,stdin=None):
 r=sp.run([ffmpeg,'-nostdin','-hide_banner','-v','error','-threads','1',*map(str,args)],input=stdin,stdout=sp.PIPE,stderr=sp.PIPE,creationflags=sp.CREATE_NO_WINDOW,timeout=45)
 if r.returncode:raise RuntimeError(r.stderr[-360:])
 return r.stdout
formats=[("pcm_s16le","wav"),("pcm_s24be","aiff"),("pcm_f32le","wav"),("flac","flac"),("wavpack","wv"),("alac","m4a"),("tta","tta"),("aac","m4a"),("libmp3lame","mp3"),("libopus","ogg"),("ac3","ac3"),("vorbis","ogg")]
manifest=[]
for hz in (44100,48000,96000):
 rng=random.Random(450114+hz)
 control=array.array('h',(rng.randrange(-13312,13313) for _ in range(2*(hz*2+23)))).tobytes()
 for codec,ext in formats:
  if hz>48000 and codec in ["libmp3lame","ac3","libopus"]:continue
  if codec=='libopus' and hz!=48000:continue
  outfile=base/f'{codec}-{hz}.{ext}'
  when=['-strict','-2'] if codec=='vorbis' else []
  run(['-y','-f','s16le','-ar',hz,'-ac',2,'-i','pipe:0','-map','0:a:0','-c:a',codec,*when,'-threads','1','-map_metadata','-1',outfile],control)
  decoded=run(['-i',outfile,'-ac','2','-ar','48000','-c:a','pcm_f32le','-f','f32le','pipe:1'])
  assert decoded and len(decoded)%8==0
  if hz==48000 and codec in ['pcm_s16le','pcm_s24be','pcm_f32le','wavpack','flac','alac','tta']:
   direct=array.array('f',(n/32768 for n in array.array('h',control))).tobytes()
   assert decoded==direct,(codec,len(decoded),len(direct))
  (base/(outfile.name+'.pcm')).write_bytes(decoded)
  manifest.append(outfile.name)
(base/'matrix.txt').write_text('\n'.join(manifest)+'\n',encoding='ascii')
print('Generated and decoded',len(manifest),'stereo fixtures with exact PCM output references')
