# Standalone synthetic sparse-header differential test. Never edits source media.
from pathlib import Path
import os,sys,json,hashlib,subprocess as sp
base=Path(__file__).parent.resolve()
ff=os.environ['REDUX_TEST_FFMPEG']; fp=os.environ['REDUX_TEST_FFPROBE']
def execute(args):
 p=sp.run([str(a) for a in args],stdin=sp.DEVNULL,stdout=sp.PIPE,stderr=sp.PIPE,creationflags=sp.CREATE_NO_WINDOW,timeout=70)
 if p.returncode:raise RuntimeError((p.returncode,p.stderr[-280:]))
 return p.stdout
def bits(data,pos,id=False):
 v=data[pos];assert v
 n=9-v.bit_length()
 val=int.from_bytes(data[pos:pos+n],'big')
 return (val if id else val&((1<<(n*7))-1)),pos+n
def children(d,start,end):
 p=start
 while p<end:
  k,a=bits(d,p,True);length,b=bits(d,a)
  q=b+length
  if length==(1<<(7*(b-a)))-1 and k==0x18538067:q=end
  if q>end:raise ValueError('bad ebml')
  yield k,a,b,q
  p=q
def vint(n,w):
 assert 0<=n<(1<<(w*7))-1
 return (n|(1<<(7*w))).to_bytes(w,'big')
def empty_arrays(d):
 for k,a,s,e in children(d,0,len(d)):
  if k!=0x18538067:continue
  for i,_,b,f in children(d,s,e):
   if i!=0x1654ae6b:continue
   for t,_,p,q in children(d,b,f):
    if t!=0xae:continue
    if not any(m==0x86 and d[z:x]==b'V_MPEGH/ISO/HEVC' for m,_,z,x in children(d,p,q)):continue
    for kind,c,l,r in children(d,p,q):
     if kind!=0x63a2:continue
     assert d[l]==1 and d[l+22]>0 and r-l>32
     remaining=r-l-23
     out=d[:c]+vint(23,l-c)+d[l:l+22]+b'\x00\xec'+vint(remaining-4,3)+bytes(remaining-4)+d[r:]
     assert len(out)==len(d)
     return out
 raise ValueError('absent hvcC')
def sha(d):return hashlib.sha256(d).hexdigest()
def info(f):
 data=json.loads(execute([fp,'-v','error','-show_packets','-show_streams','-show_data_hash','sha256','-show_entries','stream=codec_name,extradata_size,has_b_frames:packet=stream_index,pos,size,pts_time,dts_time,flags,data_hash','-of','json',f]))
 normalized=[tuple(p.get(k) for k in ('stream_index','size','pts_time','dts_time','flags','data_hash')) for p in data['packets']]
 frames=execute([ff,'-nostdin','-v','error','-threads','1','-i',f,'-map','0:v','-an','-sn','-pix_fmt','yuv420p10le','-f','rawvideo','pipe:1'])
 assert len(frames)==320*180*3*36
 return dict(name=f.name,n=len(data['streams']),meta=data['streams'][0],packets=sha(json.dumps(normalized).encode()),decoded=sha(frames),timing_and_hashes=normalized)
side=base/'synthetic.srt';side.write_text('1\n00:00:00,120 --> 00:00:00,810\nMPC-REDUX Ω\n\n2\n00:00:01,100 --> 00:00:01,480\nlast\n',encoding='utf-8')
result=[]
for subs in (0,2,54):
 src=base/f'full-{subs}.mkv'
 args=[ff,'-hide_banner','-nostdin','-v','error','-y','-f','lavfi','-i','testsrc2=size=320x180:rate=24:duration=1.5','-f','lavfi','-i','anullsrc=r=48000:cl=5.1:d=1.5','-i',side,'-map','0:v:0','-map','1:a:0']
 for i in range(subs):args+=['-map','2:s:0']
 args+=['-c:v','libx265','-pix_fmt','yuv420p10le','-threads','1','-x265-params','log-level=error:repeat-headers=1:keyint=24:min-keyint=24:frame-threads=1:pools=1:bframes=4:colorprim=bt2020:transfer=smpte2084:colormatrix=bt2020nc:range=limited:chromaloc=2','-c:a','eac3','-b:a','384k','-c:s','srt','-map_metadata','-1','-write_crc32','0',src]
 execute(args)
 alt=base/f'inband-{subs}.mkv'
 alt.write_bytes(empty_arrays(src.read_bytes()))
 orig=info(src);inline=info(alt)
 assert orig['n']==subs+2 and orig['n']==inline['n']
 assert inline['meta']['extradata_size']==23
 assert orig['decoded']==inline['decoded']
 # FFprobe initially lacks SPS when there are no arrays. Preserve separate DTS oracles.
 expected=list(orig['timing_and_hashes'])
 video=[i for i,row in enumerate(expected) if row[0]==0]
 assert len(video)==36 and expected[video[0]][3] is None and expected[video[1]][3] is None and expected[video[2]][3]=='0.000000'
 for i,ts in zip([video[0],video[2]],['0.000000',None]):
  row=list(expected[i]);row[3]=ts;expected[i]=tuple(row)
 assert inline['timing_and_hashes']==expected
 assert sha(json.dumps(expected).encode())==inline['packets']
 assert orig['packets']!=inline['packets']
 result.extend((orig,inline))
 print('Matched FFmpeg per-packet contents and 36 frame bytes',orig['n'],orig['meta']['extradata_size'],inline['meta']['extradata_size'])
(base/'evidence.json').write_text(json.dumps(result,indent=2))
