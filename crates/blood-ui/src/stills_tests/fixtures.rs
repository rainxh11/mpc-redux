use std::{fs, path::{Path,PathBuf}, process::Command};

pub struct Media { pub dir: tempfile::TempDir }
impl Media {
 pub fn new()->Self {Self{dir:tempfile::tempdir().unwrap()}}
 pub fn path(&self,name:&str)->PathBuf{self.dir.path().join(name)}
 pub fn run(&self,args:&[&str]) {
  let out=Command::new(std::env::var_os("REDUX_TEST_FFMPEG").expect("set REDUX_TEST_FFMPEG"))
   .current_dir(self.dir.path()).args(["-nostdin","-loglevel","error","-filter_threads","1"])
   .args(["-threads","1","-y"]).args(args).output().expect("run FFmpeg");
  assert!(out.status.success(),"FFmpeg: {}",String::from_utf8_lossy(&out.stderr));
 }
 pub fn text(&self)->PathBuf {
  fs::write(self.path("cues.srt"),"1\n00:00:00,100 --> 00:00:01,000\nFirst cue\n\n2\n00:00:04,000 --> 00:00:05,000\nUnseen العربية cue\n").unwrap();
  self.run(&["-f","lavfi","-i","testsrc2=size=128x72:rate=4:duration=8","-i","cues.srt","-map","0:v","-map","1:s","-c:v","ffv1","-c:s","srt","unseen.mkv"]);
  self.path("unseen.mkv")
 }
 pub fn bitmap(&self) {
  fn segment(out:&mut Vec<u8>,ms:u32,kind:u8,data:&[u8]) {out.extend_from_slice(b"PG");out.extend_from_slice(&(ms*90).to_be_bytes());out.extend_from_slice(&[0;4]);out.push(kind);out.extend_from_slice(&(data.len() as u16).to_be_bytes());out.extend_from_slice(data);}
  let mut data=Vec::new();let mut object=vec![0,2,0,192,0,4,68,0,32,0,32];
  for _ in 0..32 {object.extend_from_slice(&[1;32]);object.extend_from_slice(&[0,0]);}
  segment(&mut data,200,22,&[0,64,0,64,16,0,1,128,0,0,1,0,2,0,0,0,16,0,16]);
  segment(&mut data,200,20,&[0,0,1,81,240,90,255]);segment(&mut data,200,21,&object);segment(&mut data,200,128,&[]);
  segment(&mut data,2200,22,&[0,64,0,64,16,0,2,0,0,0,0]);segment(&mut data,2200,128,&[]);
  fs::write(self.path("source.sup"),data).unwrap();
  self.run(&["-f","lavfi","-i","testsrc2=size=64x64:rate=4:duration=4","-i","source.sup","-map","0:v","-map","1:s","-c:v","ffv1","-c:s","copy","pgs.mkv"]);
  self.run(&["-f","lavfi","-i","testsrc2=size=64x64:rate=4:duration=4","-fix_sub_duration","-i","source.sup","-map","0:v","-map","1:s","-c:v","ffv1","-c:s","dvdsub","dvd.mkv"]);
  self.run(&["-i","pgs.mkv","-map","0:v","-map","0:s","-c:v","mpeg2video","-c:s","dvbsub","dvb.ts"]);
 }
 pub fn xsub(&self) {
  self.bitmap();
  self.run(&["-i","dvd.mkv","-map","0:v","-map","0:s","-c:v","mpeg4","-c:s","xsub","xsub.avi"]);
  let path=self.path("xsub.avi");let mut bytes=fs::read(&path).unwrap();
  let at=find(&bytes,b"[00:");bytes[at..at+27].copy_from_slice(b"[00:00:01.250-00:00:03.500]");fs::write(&path,&bytes).unwrap();
  let movi=find(&bytes,b"movi");let idx=find(&bytes,b"idx1");let packet=at-8;assert_eq!(&bytes[packet..packet+4],b"01sb");
  let old=read32(&bytes,packet+4);assert!(old>=53 && old%2==1);
  let tags:Vec<_>=bytes.windows(4).enumerate().filter_map(|(i,w)|(w==b"DXSB").then_some(i)).collect();assert_eq!(tags.len(),2);
  for tag in tags {bytes[tag+3]=b'A';}
  let mut pos=idx+8;let end=pos+read32(&bytes,idx+4) as usize;
  while pos+16<=end {let off=read32(&bytes,pos+8) as usize;let absolute=movi+off; if absolute==packet {write32(&mut bytes,pos+12,old+4);} else if absolute>packet {let new=off as u32+4;write32(&mut bytes,pos+8,new);} pos+=16;}
  write32(&mut bytes,packet+4,old+4);let riff=read32(&bytes,4)+4;write32(&mut bytes,4,riff);let size=read32(&bytes,movi-4)+4;write32(&mut bytes,movi-4,size);
  bytes.splice(at+53..at+53,[0,64,128,255]);fs::write(self.path("alpha.avi"),bytes).unwrap();
 }
}
fn find(data:&[u8],needle:&[u8])->usize{data.windows(needle.len()).position(|w|w==needle).expect("AVI fixture structure")}
fn read32(data:&[u8],at:usize)->u32{u32::from_le_bytes(data[at..at+4].try_into().unwrap())}
fn write32(data:&mut [u8],at:usize,n:u32){data[at..at+4].copy_from_slice(&n.to_le_bytes());}
pub fn str_path(p:&Path)->&str{p.to_str().expect("UTF-8 temporary path")}

