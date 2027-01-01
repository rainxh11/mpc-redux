from pathlib import Path
import os,sys,subprocess as sp,hashlib,json
base=Path(__file__).parent.resolve()
ff=os.environ['REDUX_TEST_FFMPEG'];fp=os.environ['REDUX_TEST_FFPROBE']
def run(args,timeout=90):
 r=sp.run(list(map(str,args)),stdin=sp.DEVNULL,stdout=sp.PIPE,stderr=sp.PIPE,timeout=timeout,creationflags=sp.CREATE_NO_WINDOW)
 if r.returncode:raise RuntimeError(r.stderr[-500:])
 return r.stdout
def args(v):
 if v.startswith('avc'):return ['-c:v','libx264','-preset','veryfast','-bf','3' if v=='avcb' else '0','-g','12','-x264-params','threads=1:scenecut=0']
 if v.startswith('hevc'):return ['-c:v','libx265','-preset','ultrafast','-x265-params','log-level=error:keyint=12:frame-threads=1:pools=1:repeat-headers=1:bframes='+('3' if v=='hevcb' else '0')]
 if v=='vp9':return ['-c:v','libvpx-vp9','-deadline','realtime','-cpu-used','6','-g','12']
 if v=='av1':return ['-c:v','libaom-av1','-cpu-used','8','-row-mt','0','-lag-in-frames','0','-g','12']
 if v in ('mpeg2video','mpeg4'):return ['-c:v',v,'-q:v','4','-g','12','-bf','2']
 if v=='wmv2':return ['-c:v',v,'-g','12','-b:v','300k']
 return ['-c:v',v,'-g','12']
cases=[]
for ext in ('mkv','mp4','ts'):
 for v in ('avc','avcb','hevc','hevcb'):
  for ac in ('aac','ac3'):
   if ext=='mp4' and ac=='ac3':continue
   cases.append((ext,v,ac))
cases+=[('mkv','av1','aac'),('mkv','vp9','libopus'),('mkv','ffv1','pcm_s16le'),('mkv','avcb','flac'),('mkv','avc','eac3'),('mkv','mpeg2video','mp2'),('mp4','av1','aac'),('mp4','mpeg4','aac'),('mp4','avc','alac'),('mp4','avc','aac-fmp4'),('avi','mpeg4','libmp3lame'),('avi','mjpeg','pcm_s16le'),('avi','ffv1','pcm_s16le'),('avi','avc','ac3'),('flv','avc','aac'),('flv','flv','libmp3lame'),('webm','vp9','libopus'),('webm','libvpx','libvorbis'),('webm','av1','libopus'),('asf','wmv2','wmav2'),('mpg','mpeg2video','mp2'),('ts','mpeg2video','ac3'),('m2ts','avc','ac3'),('m2ts','hevc','eac3')]
data=[]
for i,(container,video,audio) in enumerate(cases):
 f=base/(f'{i:02}-{video}-{audio}.{container}')
 cmd=[ff,'-nostdin','-y','-hide_banner','-v','error','-f','lavfi','-i','testsrc2=size=160x96:rate=24:duration=1.5','-f','lavfi','-i','anoisesrc=color=white:seed=12435:amplitude=0.1:sample_rate=48000:duration=1.5','-map','0:v:0','-map','1:a:0','-threads','1',*args(video),'-ac','2','-c:a',audio.split('-')[0],'-ar','48000']
 if video=='mjpeg':cmd+=['-pix_fmt','yuvj420p']
 elif video.startswith('hevc'):cmd+=['-pix_fmt','yuv420p10le']
 if audio.endswith('fmp4'):cmd+=['-movflags','empty_moov+frag_keyframe+default_base_moof']
 try:
  run(cmd+[f])
  details=json.loads(run([fp,'-v','error','-count_packets','-show_entries','stream=codec_name,nb_read_packets,duration,start_time:format=duration','-of','json',f]))
  assert len(details['streams'])==2
  raw=run([ff,'-nostdin','-v','error','-threads','1','-i',f,'-map','0:v:0','-an','-f','rawvideo','-pix_fmt','yuv420p','-fps_mode','passthrough','pipe:1'])
  assert len(raw)==160*96*36*3//2,len(raw)
  data.append(dict(name=f.name,hash=hashlib.sha256(f.read_bytes()).hexdigest(),decoded=hashlib.sha256(raw).hexdigest(),details=details))
 except Exception as error:
  print('control failure',f.name,str(error)[:150])
(base/'metadata.json').write_text(json.dumps(data,indent=1))
(base/'files.txt').write_text('\n'.join(r['name'] for r in data)+'\n')
print('verified',len(data),'of',len(cases),'controls',flush=True)
assert len(data)==len(cases)
