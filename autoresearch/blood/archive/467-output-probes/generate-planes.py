from pathlib import Path
from array import array
import subprocess as sp,sys,os,json
base=Path(__file__).resolve().parent
ff=os.environ['REDUX_TEST_FFMPEG'];probe=os.environ['REDUX_TEST_FFPROBE']
def run(cmd,stdin=None):
 r=sp.run([str(x) for x in cmd],input=stdin,stdout=sp.PIPE,stderr=sp.PIPE,creationflags=sp.CREATE_NO_WINDOW,timeout=50)
 if r.returncode:raise RuntimeError(r.stderr[-360:])
 return r.stdout
manifest=[]
for sub in ('420','422','444'):
 for depth in (8,9,10,12,14,16):
  w,h=65,49
  fmt='yuv'+sub+'p'+(str(depth)+'le' if depth!=8 else '')
  out=base/(fmt+'.mkv'); side=base/(fmt+'.ref')
  pixels=array('H' if depth>8 else 'B')
  n=8
  for t in range(n):
   for plane in range(3):
    cw=w if plane==0 or sub=='444' else (w+1)//2
    ch=h if plane==0 or sub!='420' else (h+1)//2
    for y in range(ch):
     for x in range(cw): pixels.append(((37*x+347*y+714*t+1231*plane+7*x*y)% (1<<depth)))
  data=pixels.tobytes()
  args=[ff,'-nostdin','-v','error','-y','-f','rawvideo','-pix_fmt',fmt,'-s','65x49','-framerate','10','-i','pipe:0','-an','-threads','1','-c:v','ffv1','-g','1','-slicecrc','1','-level','3',out]
  run(args,data)
  actual=run([probe,'-v','error','-show_entries','stream=pix_fmt','-of','csv=p=0',out]).decode().strip()
  assert actual==fmt,(actual,fmt)
  decoded=run([ff,'-nostdin','-v','error','-i',out,'-f','rawvideo','-pix_fmt',fmt,'pipe:1'])
  assert data==decoded,(fmt,'FFmpeg lossless control')
  side.write_bytes(data)
  manifest.append((out.name,fmt,depth,w,h,n,0,'',0))
for name,codec,pix,hwpix in [('avc','libx264','yuv420p','nv12'),('hevc','libx265','yuv420p10le','p010le')]:
 w,h,n=320,240,20
 out=base/(name+'.mp4')
 args=[ff,'-nostdin','-v','error','-y','-f','lavfi','-i',f'testsrc2=size={w}x{h}:rate=10:duration=2','-map','0:v:0','-an','-threads','1','-c:v',codec,'-pix_fmt',pix,'-bf','2','-g','10']
 if name=='hevc':args+=['-x265-params','log-level=error:pools=1:frame-threads=1:colorprim=bt2020:transfer=smpte2084:colormatrix=bt2020nc:range=limited:chromaloc=0:hdr10=1:max-cll=1000,400:master-display=G(13250,34500)B(7500,3000)R(34000,16000)WP(15635,16450)L(10000000,50)']
 run(args+[out])
 for i,f in enumerate((pix,hwpix)):
  data=run([ff,'-nostdin','-v','error','-threads','1','-i',out,'-f','rawvideo','-pix_fmt',f,'pipe:1'])
  assert len(data)==w*h*3*n//(1 if name=='hevc' else 2)
  (base/(name+('-hw' if i else '')+'.ref')).write_bytes(data)
  manifest.append((out.name,f,10 if name=='hevc' else 8,w,h,n,i,'-hw' if i else '',int(name=='hevc')))
(base/'matrix.txt').write_text('\n'.join('\t'.join(map(str,row)) for row in manifest)+'\n',encoding='ascii')
print('Controls verified',len(manifest),'individual source to raw formats including exact software and D3D11 download targets')
