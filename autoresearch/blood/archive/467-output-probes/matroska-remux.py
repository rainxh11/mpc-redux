from pathlib import Path
import os,json,hashlib,subprocess,sys
exe,base,output,tag=Path(sys.argv[1]).resolve(),Path(sys.argv[2]),Path(sys.argv[3]),sys.argv[4]
assert exe.exists()
outdir=base/tag
outdir.mkdir()
allrows=[]
for item in json.loads((base/'evidence.json').read_text()):
 src=base/item['name']
 sha=hashlib.sha256(src.read_bytes()).hexdigest()
 target=outdir/src.name
 p=subprocess.run([str(exe),'--blood-remux',str(src),str(target)],capture_output=True,creationflags=subprocess.CREATE_NO_WINDOW,timeout=25)
 ret={'file':item['name'],'status':p.returncode,'target':target.is_file(),'err':p.stderr.decode(errors='replace')[-180:]}
 assert sha==hashlib.sha256(src.read_bytes()).hexdigest()
 if p.returncode==0:
  decoded=subprocess.check_output([os.environ['REDUX_TEST_FFMPEG'],'-v','error','-nostdin','-i',str(target),'-map','0:v','-an','-sn','-pix_fmt','yuv420p10le','-f','rawvideo','pipe:1'],creationflags=subprocess.CREATE_NO_WINDOW)
  ret['identical']=hashlib.sha256(decoded).hexdigest()==item['decoded']
 else:assert not target.exists()
 allrows.append(ret)
 print(item['name'],p.returncode,ret.get('identical','refused'),ret['err'][:128],flush=True)
(output/(tag+'-mkv.json')).write_text(json.dumps(allrows,indent=2))
assert len(allrows)==6 and all(a.get('identical') for a in allrows)
