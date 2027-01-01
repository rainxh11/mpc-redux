//! Borrow a single decoder-thread reader from the codec library. The decoder
//! closes the format and AVIO contexts before its boxed source is released.
use super::{Cancel, Decoder};
use std::{io::{Read, Seek, SeekFrom}, panic::{catch_unwind, AssertUnwindSafe}};

pub(super) trait SeekRead: Read + Seek + Send {}
impl<T: Read + Seek + Send> SeekRead for T {}

pub(super) enum Source {
    File(Box<dyn SeekRead>, u64),
    Live(Box<dyn Read + Send>),
}

#[repr(C)]
struct Callbacks {
    source: *mut Source,
    read: unsafe extern "C" fn(*mut Source, *mut u8, i32) -> i32,
    seek: unsafe extern "C" fn(*mut Source, i64, i32) -> i64,
}

unsafe extern "C" {
    fn redux_decode_open_reader(callbacks:u64,cancel:u64,seekable:i32,hardware:i32)->u64;
}

unsafe extern "C" fn read(source:*mut Source,out:*mut u8,capacity:i32)->i32 {
    if source.is_null() || out.is_null() || capacity <= 0 {return -1}
    catch_unwind(AssertUnwindSafe(|| {
        // The AVIO callback borrows only the writable slice supplied by FFmpeg.
        let dst=unsafe {std::slice::from_raw_parts_mut(out,capacity as usize)};
        let result=match unsafe {&mut *source} {
            Source::File(r,_)=>r.read(dst),
            Source::Live(r)=>r.read(dst),
        };
        result.ok().filter(|&n| n<=dst.len()).map_or(-1,|n|n as i32)
    })).unwrap_or(-1)
}
unsafe extern "C" fn seek(source:*mut Source,offset:i64,origin:i32)->i64 {
    if source.is_null() {return -1}
    catch_unwind(AssertUnwindSafe(|| {
        let Source::File(r,len) = (unsafe {&mut *source}) else {return -1};
        let from = match origin {
            0 if offset>=0 => SeekFrom::Start(offset as u64),
            1 => SeekFrom::Current(offset),
            2 => SeekFrom::End(offset),
            3 => return i64::try_from(*len).unwrap_or(-1),
            _ => return -1,
        };
        r.seek(from).ok().and_then(|n| i64::try_from(n).ok()).unwrap_or(-1)
    })).unwrap_or(-1)
}

impl Decoder {
    fn from_source(source:Source,cancel:&Cancel,hardware:bool)->Result<Self,String> {
        if cancel.cancelled() {return Err("Opening cancelled".into())}
        let seekable=matches!(source,Source::File(..));
        let mut source=Box::new(source);
        let callbacks=Callbacks {source: &mut *source, read, seek};
        // The adapter copies the function pointers and only borrows the box.
        let handle=unsafe {redux_decode_open_reader(&callbacks as *const _ as u64,
            cancel.0.raw, seekable.into(),hardware.into())};
        let mut decoder=Self::from_handle(handle,cancel.clone())?;
        decoder.reader=Some(source);
        Ok(decoder)
    }

    pub fn open_reader<R:Read+Seek+Send+'static>(mut source:R,cancel:&Cancel,hw:bool)->Result<Self,String> {
        if cancel.cancelled() {return Err("Opening cancelled".into())}
        let length=source.seek(SeekFrom::End(0)).map_err(|e|e.to_string())?;
        if cancel.cancelled() {return Err("Opening cancelled".into())}
        if length==0 || length>i64::MAX as u64 {return Err("Invalid media reader size".into())}
        source.rewind().map_err(|e|e.to_string())?;
        let cached=crate::read_cache::Cached::with_cancel(source,512*1024,cancel.0.io.flag());
        Self::from_source(Source::File(Box::new(cached),length),cancel,hw)
    }

    pub fn open_live<R:Read+Send+'static>(source:R,cancel:&Cancel)->Result<Self,String> {
        Self::from_source(Source::Live(Box::new(source)),cancel,false)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::decode::Frame;
    use std::io::Cursor;

    #[test]
    fn cancelled_open_skips_io_and_drops_in_flight_cache_results() {
        struct Unexpected;
        impl Read for Unexpected {
            fn read(&mut self,_:&mut [u8])->std::io::Result<usize> {panic!("read after cancel")}
        }
        impl Seek for Unexpected {
            fn seek(&mut self,_:SeekFrom)->std::io::Result<u64> {panic!("seek after cancel")}
        }
        let cancel=Cancel::default();
        cancel.cancel();
        assert!(Decoder::open_reader(Unexpected,&cancel,false).is_err());
        assert!(Decoder::open_media(r"Z:\Track01.cda",&cancel,false).is_err());

        struct Late(Cancel,Cursor<Vec<u8>>);
        impl Seek for Late {
            fn seek(&mut self,p:SeekFrom)->std::io::Result<u64> {self.1.seek(p)}
        }
        impl Read for Late {
            fn read(&mut self,out:&mut [u8])->std::io::Result<usize> {
                let bytes=self.1.read(out)?;
                self.0.cancel();
                Ok(bytes)
            }
        }
        let cancel=Cancel::default();
        let mut cached=crate::read_cache::Cached::with_cancel(
            Late(cancel.clone(),Cursor::new(vec![42;128])), 128, cancel.0.io.flag());
        let mut untouched=[0;8];
        assert_eq!(cached.read(&mut untouched).unwrap_err().kind(),std::io::ErrorKind::Interrupted);
        assert_eq!(untouched,[0;8]);
        assert!(cancel.cancelled());
        assert!(cancel.0.io.is_cancelled());
    }
    fn samples(d:&mut Decoder) -> Vec<f32> {
        let mut all=Vec::new();
        while let Some(frame)=d.next_frame().unwrap() {
            if let Frame::Audio{samples,..}=frame {all.extend(samples);}
        }
        all
    }
    #[test]
    fn borrowed_callbacks_decode_seek_cancel_and_reject_nested_protocols() {
        let path=crate::decode::tests::wav_fixture();
        let data=std::fs::read(&path).unwrap();
        let mut file=Decoder::open(path.to_str().unwrap()).unwrap();
        let cancel=Cancel::default();
        let mut custom=Decoder::open_reader(Cursor::new(data.clone()),&cancel,false).unwrap();
        let mut live=Decoder::open_live(Cursor::new(data.clone()),&cancel).unwrap();
        let expected=samples(&mut file);
        assert!(!expected.is_empty());
        assert_eq!(samples(&mut custom),expected);
        assert_eq!(samples(&mut live),expected);
        file.seek(21).unwrap();
        custom.seek(21).unwrap();
        assert_eq!(samples(&mut custom),samples(&mut file));
        drop((file,live,custom));
        let playlist=format!("ffconcat version 1.0\nfile '{}'\n",path.display());
        assert!(Decoder::open_reader(Cursor::new(playlist.into_bytes()),&cancel,false).is_err());
        cancel.cancel();
        assert!(Decoder::open_reader(Cursor::new(data),&cancel,false).is_err());
        std::fs::remove_file(&path).unwrap();
    }
}
