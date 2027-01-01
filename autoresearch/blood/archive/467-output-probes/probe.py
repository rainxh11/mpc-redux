# Independent verification of the displayed path against original MPC Video Renderer HLSL.
from pathlib import Path
from array import array
import argparse, ctypes as c, ctypes.wintypes as w, json, sys, os, subprocess as sp, hashlib, time, runpy
p=argparse.ArgumentParser()
p.add_argument("operation",choices=['generate','present'])
p.add_argument("--exe",type=Path)
p.add_argument("--name",default='candidate')
p.add_argument("--mode",choices=['pq','hlg'],default='pq')
args=p.parse_args()
base=Path(__file__).resolve().parent
scratch=base.parent
project=Path.cwd()
proof=project/'.cache'/'blood-jan01b'
ffmpeg=os.environ["REDUX_TEST_FFMPEG"]
probe=os.environ["REDUX_TEST_FFPROBE"]
transfer='smpte2084' if args.mode=='pq' else 'arib-std-b67'
movie=base/f'{args.mode}.mkv'
src=base/f'{args.mode}.yuv'
ref=scratch/'VideoRenderer-0.11.1'/'Shaders'/'d3d11'/f'ps_fixconvert_{args.mode}_to_sdr_tonemap.hlsl'
refexe=base/'reference.exe'
manifest=proof/f'{args.mode}-reference.json'
cells=[(y,512,512) for y in (64,150,260,380,470,550,635,725)]
cells += [(390,480,560),(390,550,480),(390,460,470),(390,590,560),(425,390,682),(450,450,600),(450,560,540),(450,440,550)]
cells += [(220,520,485),(220,475,515),(615,575,520),(615,490,557),(675,535,490),(720,550,455),(785,530,555),(940,512,512)]
def run(cmd,data=None):
 r=sp.run([str(x) for x in cmd],input=data,stdout=sp.PIPE,stderr=sp.PIPE,creationflags=sp.CREATE_NO_WINDOW,timeout=65)
 if r.returncode:raise RuntimeError(r.stderr[-770:])
 return r.stdout
def native_shader():
 result=run([refexe,ref,125,1000],b''.join(('%d %d %d\n'%v).encode('ascii') for v in cells))
 rgb=[list(map(int,l.split())) for l in result.decode().splitlines()]
 assert len(rgb)==len(cells) and all(len(c)==3 for c in rgb)
 assert rgb[0]==[0,0,0] and min(rgb[-1])>=253
 assert all(rgb[k][0]<=rgb[k+1][0] for k in range(7))
 return rgb
if args.operation=='generate':
 pixels=array('H')
 for plane,scale in enumerate((1,2,2)):
  for y in range(216//scale):
   row=(y*scale)//72
   for column in range(8):
    pixels.extend([cells[8*row+column][plane]]*(48//scale))
 src.write_bytes(pixels.tobytes())
 conf='repeat-headers=1:log-level=error:frame-threads=1:pools=1:lossless=1:keyint=8:bframes=0:colorprim=bt2020:transfer='+transfer+':colormatrix=bt2020nc:range=limited:chromaloc=0'
 if args.mode=='pq':conf+=':hdr10=1:max-cll=1000,400:master-display=G(13250,34500)B(7500,3000)R(34000,16000)WP(15635,16450)L(10000000,50)'
 run([ffmpeg,'-y','-nostdin','-hide_banner','-v','error','-stream_loop','-1','-f','rawvideo','-pixel_format','yuv420p10le','-video_size','384x216','-framerate','5','-colorspace','bt2020nc','-color_primaries','bt2020','-color_trc',transfer,'-color_range','tv','-chroma_sample_location','left','-i',src,'-frames:v','110','-an','-c:v','libx265','-x265-params',conf,'-color_primaries','bt2020','-color_trc',transfer,'-colorspace','bt2020nc','-color_range','tv','-chroma_sample_location','left',movie])
 info=json.loads(run([probe,'-v','error','-read_intervals','%+#4','-select_streams','v:0','-show_frames','-of','json',movie]))['frames'][0]
 decoded=run([ffmpeg,'-nostdin','-v','error','-i',movie,'-frames:v','1','-f','rawvideo','-pix_fmt','yuv420p10le','pipe:1'])
 assert src.read_bytes()==decoded
 assert info['color_transfer']==transfer and info['color_primaries']=='bt2020' and info['color_space']=='bt2020nc' and info['chroma_location']=='left' and info['color_range']=='tv' and info['pix_fmt']=='yuv420p10le',info
 if args.mode=='pq':assert any(str(r.get("max_content"))=="1000" for r in info.get("side_data_list",[])),info
 data={'sourceHash':hashlib.sha256(movie.read_bytes()).hexdigest(),'frameHash':hashlib.sha256(decoded).hexdigest(),'stream':info,'cells':cells,'rgb':native_shader(),'shader':ref.name,'referenceHash':hashlib.sha256(ref.read_bytes()).hexdigest()}
 manifest.write_text(json.dumps(data,ensure_ascii=False,indent=2),encoding='utf-8')
 print('Reference validated',args.mode,info['pix_fmt'],info['chroma_location'],data['rgb'][:8])
 sys.exit(0)
assert args.exe and args.exe.is_file() and os.environ.get('MPC_TEST_SECONDARY')=='1'
sys.path.insert(0,str(project/'scripts'))
import smoke
bindings=runpy.run_path(str(project/'scripts/blood-smoke.py'))
_,display=smoke.secondary_display()
assert not display.flags&1
data=json.loads(manifest.read_text(encoding='utf8'))
assert data['sourceHash']==hashlib.sha256(movie.read_bytes()).hexdigest()
assert native_shader()==data['rgb']
dst=base/(args.name+'-'+args.mode)
dst.mkdir()
user=bindings['user'];gdi=bindings['gdi']
def sample(proc,hwnd):
 assert hwnd in [h for h,_,_ in bindings['owned_windows'](proc)]
 origin=w.POINT()
 assert user.ClientToScreen(w.HWND(hwnd),c.byref(origin))
 width,height=smoke.dimensions(hwnd)
 scale=min(width/384,height/216)
 out=[]
 dc=user.GetDC(None)
 try:
  for index in range(len(cells)):
   left=round(origin.x+width/2+((index%8+.5)*48-192)*scale)
   top=round(origin.y+height/2+((index//8+.5)*72-108)*scale)
   values=[]
   for dx,dy in [(0,0),(-2,-2),(2,2),(-2,2),(2,-2)]:
    xy=w.POINT(left+dx,top+dy)
    if user.WindowFromPoint(xy)!=hwnd:return None
    pix=gdi.GetPixel(dc,xy.x,xy.y)
    if pix==0xffffffff:return None
    values.append([pix&255,pix>>8&255,pix>>16&255])
   out.append([sorted(ch)[2] for ch in zip(*values)])
 finally:user.ReleaseDC(None,dc)
 if min(out[-1])<170 or max(out[0])>55 or not any(max(c)-min(c)>30 for c in out):return None
 return out
with bindings['player_window'](args.exe.resolve(),dst,movie,display) as (proc,hwnd):
 got=smoke.wait_for(lambda:sample(proc,hwnd),15)
 time.sleep(0.36)
 second=smoke.wait_for(lambda:sample(proc,hwnd),6)
 before_exit={'first':got,'second':second,'reference':data['rgb'],'pid':proc.pid}
 (proof/(args.name+'-'+args.mode+'-before-exit.json')).write_text(json.dumps(before_exit),encoding='utf-8')
 print('Max first-panel difference',max(abs(a-b) for c,d in zip(got,data['rgb']) for a,b in zip(c,d)),flush=True)
assert max(abs(u-v) for a,b in zip(got,second) for u,v in zip(a,b))<=3,'unstable output'
errors=[[abs(a-b) for a,b in zip(c,d)] for c,d in zip(got,data['rgb'])]
maxima=[max(v) for v in errors]
result={'playerHash':hashlib.sha256(args.exe.read_bytes()).hexdigest(),'observed':got,'expected':data['rgb'],'maxDifference':max(maxima),'withinTolerance':sum(v<=3 for v in maxima),'patchCount':len(cells),'perPatch':maxima}
(proof/(args.name+'-'+args.mode+'.json')).write_text(json.dumps(result,indent=2),encoding='utf-8')
print('RGB channels within 3 levels:',result['withinTolerance'],'/',len(cells),'patches, worst channel',max(maxima))
assert max(maxima)<=3,'display differs from original GPU reference'
