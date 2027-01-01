# Silent release test with a 9-bit reflected code at the center of each frame.
from pathlib import Path
import argparse,ctypes as c,ctypes.wintypes as w,hashlib,json,os,time,subprocess as sp,runpy,sys,statistics
parser=argparse.ArgumentParser()
parser.add_argument("task",choices=('generate','display'))
parser.add_argument('name')
parser.add_argument('height',type=int)
parser.add_argument('mode',choices=['sdr','pq','hlg'])
parser.add_argument('--exe',type=Path)
a=parser.parse_args()
height=a.height;width=height*16//9; base=Path(__file__).parent.resolve()
movie=base/f'motion-{height}-{a.mode}.mp4'
proof=Path.cwd()/'.cache/blood-jan01b'
cell=width//32
y=height//2-cell//2
x=width//2-(11*cell//2)
if a.task=='generate':
 # Grayscale cells on a black row. Adjacent frame numbers flip only one cell.
 transforms=[f'drawbox=x={x}:y={y}:w={11*cell}:h={cell}:color=black:t=fill',f'drawbox=x={x}:y={y}:w={cell}:h={cell}:color=white:t=fill']
 for i in range(9):
  transforms.append(f"drawbox=x={x+(i+1)*cell}:y={y}:w={cell}:h={cell}:color=white:t=fill:enable='gt(mod(floor(n/{2**i})+floor(n/{2**(i+1)}),2),0)'")
 cmd=[os.environ['REDUX_TEST_FFMPEG'],'-nostdin','-y','-loglevel','error','-f','lavfi','-i',f'testsrc2=size={width}x{height}:rate=24:duration=13','-vf',','.join(transforms),'-an','-threads','2']
 if a.mode=='sdr':
  cmd+=['-c:v','libx264','-preset','ultrafast','-crf','16','-g','24','-bf','0','-pix_fmt','yuv420p']
 else:
  trc='smpte2084' if a.mode=='pq' else 'arib-std-b67'
  conf='log-level=error:frame-threads=1:pools=2:keyint=24:bframes=0:colorprim=bt2020:transfer='+trc+':colormatrix=bt2020nc:range=limited:chromaloc=0'
  if a.mode=='pq':conf+=':hdr10=1:max-cll=1000,400:master-display=G(13250,34500)B(7500,3000)R(34000,16000)WP(15635,16450)L(10000000,50)'
  cmd+=['-c:v','libx265','-preset','ultrafast','-crf','16','-pix_fmt','yuv420p10le','-x265-params',conf,'-colorspace','bt2020nc','-color_trc',trc,'-color_primaries','bt2020','-color_range','tv','-chroma_sample_location','left']
 sp.run(cmd+[str(movie)],creationflags=sp.CREATE_NO_WINDOW,timeout=240,check=True)
 # Independently decode the central row and verify all presented code words.
 raw=sp.check_output([os.environ['REDUX_TEST_FFMPEG'],'-v','error','-nostdin','-threads','1','-i',str(movie),'-vf',f'crop={11*cell}:2:{x}:{height//2},format=gray','-f','rawvideo','pipe:1'],creationflags=sp.CREATE_NO_WINDOW,timeout=95)
 step=22*cell
 assert len(raw)==step*312,(len(raw),step)
 for n in range(312):
  vals=[raw[n*step+cell//2+i*cell] for i in range(11)]
  assert vals[0]>190 and vals[10]<50 and all(abs(i-128)>68 for i in vals)
  gray=sum(int(c>128)<<j for j,c in enumerate(vals[1:10]))
  assert gray==(n^(n>>1)),(n,gray,vals)
 print('Validated all 312 frame codes',a.mode,height,flush=True);sys.exit(0)
sys.path.insert(0,str(Path.cwd()/'scripts'))
import smoke
bindings=runpy.run_path(str(Path.cwd()/'scripts/blood-smoke.py'))
assert a.exe and a.exe.is_file() and movie.is_file()
user=bindings['user'];gdi=bindings['gdi']
_,monitor=smoke.secondary_display()
assert not monitor.flags&1
dst=base/(a.name+'-'+movie.stem);dst.mkdir()
gdi.CreateCompatibleDC.argtypes=[w.HDC];gdi.CreateCompatibleDC.restype=w.HDC
gdi.CreateCompatibleBitmap.argtypes=[w.HDC,c.c_int,c.c_int];gdi.CreateCompatibleBitmap.restype=w.HANDLE
gdi.SelectObject.argtypes=[w.HDC,w.HANDLE];gdi.SelectObject.restype=w.HANDLE
gdi.DeleteObject.argtypes=[w.HANDLE];gdi.DeleteDC.argtypes=[w.HDC]
gdi.BitBlt.argtypes=[w.HDC,c.c_int,c.c_int,c.c_int,c.c_int,w.HDC,c.c_int,c.c_int,w.DWORD]
def readcode(hwnd,dc,mem,origin,ww,hh,scale):
 xs=[round(ww/2+(x+(i+.5)*cell-width/2)*scale) for i in range(11)]
 ypos=round(hh/2)
 for xpos in xs:
  if user.WindowFromPoint(w.POINT(origin.x+xpos,origin.y+ypos))!=hwnd:return None
 if not gdi.BitBlt(mem,xs[0],0,xs[-1]-xs[0]+1,1,dc,origin.x+xs[0],origin.y+ypos,0x00cc0020):return None
 vals=[(gdi.GetPixel(mem,i,0)>>8)&255 for i in xs]
 if not hasattr(readcode,'shown') and max(vals)>40:
  print('marker values',vals,flush=True);readcode.shown=True
 if vals[0]<190 or vals[-1]>55 or any(60<val<180 for val in vals):return None
 g=sum(int(c>128)<<j for j,c in enumerate(vals[1:10]))
 value=0
 while g:
  value^=g;g>>=1
 return value if value<312 else None
with bindings['player_window'](a.exe.resolve(),dst,movie,monitor) as (proc,hwnd):
 frames=[];times=[];bad=0;start=time.perf_counter()
 dc=user.GetDC(None);mem=gdi.CreateCompatibleDC(dc)
 bmp=gdi.CreateCompatibleBitmap(dc,monitor.bounds.right-monitor.bounds.left,1);old=gdi.SelectObject(mem,bmp)
 try:
  fix=-1
  while time.perf_counter()-start<13:
   now=time.perf_counter()
   if now-fix>.25:
    assert hwnd in [h for h,_,_ in bindings['owned_windows'](proc)]
    origin=w.POINT();assert user.ClientToScreen(w.HWND(hwnd),c.byref(origin))
    ww,hh=smoke.dimensions(hwnd);scale=min(ww/width,hh/height);fix=now
   if times and now-times[0]>=5.0:break
   idx=readcode(hwnd,dc,mem,origin,ww,hh,scale)
   if idx is None:bad+=1
   elif idx>=0:
    times.append(now)
    if not frames or idx!=frames[-1][1]:frames.append((now-times[0],idx))
   time.sleep(.005)
 finally:
  gdi.SelectObject(mem,old);gdi.DeleteObject(bmp);gdi.DeleteDC(mem);user.ReleaseDC(None,dc)
 assert frames and len(times)>1,('no readable motion',bad)
 elapsed=times[-1]-times[0]
 result={'exe':hashlib.sha256(a.exe.read_bytes()).hexdigest(),'kind':a.mode,'height':height,'hardwareRequested':os.getenv('REDUX_D3D11VA'),'seconds':elapsed,'validSamples':len(times),'invalidSamples':bad,'observed':len(frames),'frameTimeRate':(frames[-1][1]-frames[0][1])/elapsed,'uniqueRate':len(set(i for t,i in frames))/elapsed,'timeSpan':frames[-1][0],'sequence':frames}
 (proof/(a.name+'-'+movie.stem+'.json')).write_text(json.dumps(result,indent=1))
 print(str({k:v for k,v in result.items() if k not in ['sequence','exe']}),flush=True)
assert all(n>=p for (_,p),(_,n) in zip(frames,frames[1:])), 'display time reversed'
assert elapsed>=4.5 and result['frameTimeRate']>21 and result['uniqueRate']>20 and len(times)>=140,'Insufficient real-time samples'
