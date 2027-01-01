"""Create long diagnostic clips inside a fresh, local scratch directory."""
from pathlib import Path
import os, subprocess as sp, sys
base = Path(__file__).resolve().parent
work = Path.cwd().resolve()
if '.temp' not in work.parts or work == base or any(work.glob('*.mkv')):
    sys.exit('Run from a fresh directory under project .temp')
os.environ.update(TEMP=str(work), TMP=str(work), TMPDIR=str(work))
ff = os.environ['REDUX_TEST_FFMPEG']
probe = os.environ['REDUX_TEST_FFPROBE']
def run(*args):
    sp.run([ff, '-v','error','-nostdin','-n',*args], creationflags=sp.CREATE_NO_WINDOW, timeout=80,check=True)
source='sustained-eac3.mkv'
run('-f','lavfi','-i','testsrc2=size=64x48:rate=10:duration=180',
    '-f','lavfi','-i','anoisesrc=d=180:r=48000:seed=87154:color=white:amplitude=0.3',
    '-map','0:v','-map','1:a','-c:v','libx264','-threads:v','1','-preset','ultrafast',
    '-g','20','-bf','2','-pix_fmt','yuv420p','-c:a','eac3','-b:a','192k',
    '-ar','48000','-ac','2','-threads:a','1','-f','matroska',source)
def encode(name,*config):
    dest=name+'.mkv'
    run('-threads','1','-i',source,'-map','0','-c:a','copy',*config,'-write_crc32','0',dest)
    data=sp.check_output([probe,'-v','error','-count_packets','-show_entries',
        'stream=codec_name,profile,has_b_frames,nb_read_packets','-of','csv=p=0',dest],
        creationflags=sp.CREATE_NO_WINDOW,timeout=30,text=True)
    print(name, data.strip().replace('\n',' / '))
for preset in ('ultrafast','medium'):
    for b in range(4):
        encode(preset+str(b),'-c:v','libx264','-threads:v','1','-g','20','-bf',str(b),'-preset',preset)
encode('high','-c:v','libx265','-preset','ultrafast','-threads:v','1','-pix_fmt','yuv420p10le','-x265-params',
    'log-level=error:repeat-headers=1:keyint=20:min-keyint=20:frame-threads=1:pools=1:bframes=4')
