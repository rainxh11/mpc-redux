//! Local file windows and packet ownership must remain valid above 32-bit offsets.
use super::*;
use std::{cell::Cell, io::{Seek, SeekFrom, Write}, os::windows::io::AsRawHandle, ptr};
use windows_sys::Win32::System::{IO::DeviceIoControl, Ioctl::FSCTL_SET_SPARSE};

fn sparse(file: &File) {
    let mut returned = 0;
    assert_ne!(unsafe { DeviceIoControl(file.as_raw_handle(), FSCTL_SET_SPARSE,
        ptr::null(), 0, ptr::null_mut(), 0, &mut returned, ptr::null_mut()) }, 0,
        "sparse file required: {}", std::io::Error::last_os_error());
}

#[test]
fn mapped_reader_large_windows_packet_lifetime_and_cancellation() {
    let _blood = crate::BloodThread::enter().unwrap();
    let temp = tempfile::tempdir().unwrap();
    for offset in [(1u64<<31) + 7, (1u64<<32) + 7] {
        let path = temp.path().join(format!("large-{offset}.bin"));
        let mut file = File::create(&path).unwrap();
        sparse(&file);
        file.set_len(offset + 16).unwrap();
        file.seek(SeekFrom::Start(offset)).unwrap();
        file.write_all(b"packet-64-offset").unwrap();
        drop(file);
        let name = path.to_str().unwrap();
        let window = Storage::map_range(name, offset, 16).unwrap();
        assert_eq!(&*window, b"packet-64-offset");
        assert!(Storage::map_range(name, offset, 17).is_none());
        assert!(OpenOptions::new().write(true).open(&path).is_err(), "view must deny mutation");
        drop(window);
        let (kind, backing) = Storage::read_local(name, || false, |_,_| 2).unwrap();
        assert_eq!(kind, 2);
        assert!(matches!(backing, Backing::Mapped { .. }));
        let mut index = Index::new("matroska");
        index.push(0, offset as usize, 16, 0, 0, 1, true).unwrap();
        let storage = Storage::from_index(index, backing).unwrap();
        assert_eq!(storage.audio_packet(0).unwrap(), b"packet-64-offset");
        assert!(OpenOptions::new().write(true).open(&path).is_err());
        drop(storage);
        let file = OpenOptions::new().write(true).open(&path).unwrap();
        file.set_len(64).unwrap();
        drop(file);
        assert!(Storage::map_range(name, offset, 16).is_none(), "truncated range accepted");
    }
    let small = temp.path().join("small.bin");
    std::fs::write(&small, [0u8;32]).unwrap();
    let calls = Cell::new(0);
    let result = Storage::read_local(small.to_str().unwrap(), || {
        let n = calls.get(); calls.set(n+1); n >= 2
    }, |_,_| 1);
    assert!(result.is_none(), "cancelled mapping returned");
    assert!(OpenOptions::new().write(true).open(small).is_ok(), "cancel retained file handle");
}

unsafe extern "C" { fn redux_direct_kind(prefix:*const u8, len:usize)->i32; }

fn rewrite_mp4_boxes(data: &[u8], delta: u64) -> Vec<u8> {
    let mut out=Vec::new(); let mut pos=0;
    while pos<data.len() {
        let size=u32::from_be_bytes(data[pos..pos+4].try_into().unwrap()) as usize;
        assert!(size>=8 && pos+size<=data.len());
        let kind=&data[pos+4..pos+8]; let body=&data[pos+8..pos+size];
        let (name, payload) = if kind == b"stco" {
            let count=u32::from_be_bytes(body[4..8].try_into().unwrap()) as usize;
            assert_eq!(body.len(),8+count*4);
            let mut converted=body[..8].to_vec();
            for chunk in body[8..].chunks_exact(4) {
                let old=u32::from_be_bytes(chunk.try_into().unwrap()) as u64;
                converted.extend_from_slice(&(old+delta).to_be_bytes());
            }
            (b"co64".as_slice(),converted)
        } else if [b"moov".as_slice(),b"trak",b"mdia",b"minf",b"stbl"].contains(&kind) {
            (kind,rewrite_mp4_boxes(body,delta))
        } else { (kind,body.to_vec()) };
        out.extend_from_slice(&u32::try_from(payload.len()+8).unwrap().to_be_bytes());
        out.extend_from_slice(name); out.extend_from_slice(&payload); pos+=size;
    }
    out
}

fn sparse_mp4(source: &[u8], path: &std::path::Path, gap: u64) {
    let ftyp=u32::from_be_bytes(source[..4].try_into().unwrap()) as usize;
    assert_eq!(&source[4..8],b"ftyp"); assert_eq!(&source[ftyp+4..ftyp+8],b"moov");
    let moov=u32::from_be_bytes(source[ftyp..ftyp+4].try_into().unwrap()) as usize;
    let first=rewrite_mp4_boxes(&source[ftyp..ftyp+moov],0);
    let delta=gap+(first.len()-moov) as u64;
    let rewritten=rewrite_mp4_boxes(&source[ftyp..ftyp+moov],delta);
    let mut file=File::create(path).unwrap(); sparse(&file);
    file.write_all(&source[..ftyp]).unwrap();file.write_all(&rewritten).unwrap();
    file.write_all(&1u32.to_be_bytes()).unwrap();file.write_all(b"free").unwrap();file.write_all(&gap.to_be_bytes()).unwrap();
    file.seek(SeekFrom::Current((gap-16) as i64)).unwrap();
    file.write_all(&source[ftyp+moov..]).unwrap();
}

fn sparse_mkv(source: &[u8], path: &std::path::Path, gap: u64) {
    let seg=source.windows(4).position(|w|w==[0x18,0x53,0x80,0x67]).unwrap();
    let cluster=source.windows(4).position(|w|w==[0x1f,0x43,0xb6,0x75]).unwrap();
    let at=seg+4; let first=source[at]; let n=first.leading_zeros() as usize+1;
    assert!(n==8 && cluster>at+n);
    let mut size=(first & ((1u16 << (8-n))-1) as u8) as u64;
    for byte in &source[at+1..at+n] {size=size*256+u64::from(*byte);}
    let size=size+gap; assert!(size < (1u64<<56)-1);
    let mut prefix=source[..cluster].to_vec();
    // The original SeekHead contains byte offsets to the old Cues position.
    // Replace it with an equal-length Void rather than fabricate a stale index.
    let head=at+n; assert_eq!(&prefix[head..head+4], &[0x11,0x4d,0x9b,0x74]);
    let sz=prefix[head+4]; assert_ne!(sz & 0x80,0);
    let total=5+usize::from(sz & 0x7f); assert!(total>=9 && head+total<=cluster);
    let mut void_size=((total-9) as u64).to_be_bytes(); void_size[0]|=1;
    prefix[head..head+total].fill(0); prefix[head]=0xec;
    prefix[head+1..head+9].copy_from_slice(&void_size);
    let encoded=size.to_be_bytes(); prefix[at..at+8].copy_from_slice(&encoded); prefix[at]|=1;
    let void_size=gap-9; let mut header=void_size.to_be_bytes(); header[0]|=1;
    let mut file=File::create(path).unwrap();sparse(&file);file.write_all(&prefix).unwrap();
    file.write_all(&[0xec]).unwrap();file.write_all(&header).unwrap();
    file.seek(SeekFrom::Current((gap-9) as i64)).unwrap(); file.write_all(&source[cluster..]).unwrap();
}

fn crc32(bytes:&[u8])->u32 {
    let mut crc=!0u32;
    for byte in bytes { crc ^= u32::from(*byte); for _ in 0..8 { crc=(crc>>1) ^ (0xedb88320 & (0u32.wrapping_sub(crc & 1))); } }
    !crc
}

fn probe_packets(probe: &std::ffi::OsStr, path: &std::path::Path) -> Vec<(i32,u64,usize,u32)> {
    let out=std::process::Command::new(probe).args(["-v","error","-show_packets","-show_entries","packet=stream_index,pos,size,data_hash","-show_data_hash","CRC32","-of","compact=p=0:nk=0"]).arg(path).output().unwrap();
    assert!(out.status.success(),"ffprobe: {}",String::from_utf8_lossy(&out.stderr));
    let mut rows=Vec::new();
    for line in String::from_utf8(out.stdout).unwrap().lines() {
        let mut stream=None;let mut pos=None;let mut size=None;let mut hash=None;
        for field in line.split('|') {
            if let Some(v)=field.strip_prefix("stream_index=") {stream=v.parse().ok();}
            if let Some(v)=field.strip_prefix("pos=") {pos=v.parse().ok();}
            if let Some(v)=field.strip_prefix("size=") {size=v.parse().ok();}
            if let Some(v)=field.strip_prefix("data_hash=CRC32:") {hash=u32::from_str_radix(v,16).ok();}
        }
        if let (Some(a),Some(b),Some(c),Some(d))=(stream,pos,size,hash) {rows.push((a,b,c,d));}
    }
    rows.sort_unstable(); rows
}

#[test]
#[ignore="requires REDUX_TEST_FFMPEG and REDUX_TEST_FFPROBE"]
fn reader_local_sparse_mp4_mkv_packet_tracks_match_ffprobe() {
    let _blood=crate::BloodThread::enter().unwrap();
    let dir=tempfile::tempdir().unwrap();
    let ff=std::env::var_os("REDUX_TEST_FFMPEG").unwrap();
    let probe=std::env::var_os("REDUX_TEST_FFPROBE").unwrap();
    for (ext,video,audio) in [("mp4","libx264","aac"),("mkv","ffv1","pcm_s16le")] {
        let input=dir.path().join(format!("small.{ext}"));
        let mut cmd=std::process::Command::new(&ff);
        cmd.args(["-v","error","-nostdin","-y","-f","lavfi","-i","testsrc2=size=32x32:rate=5:duration=1", "-f","lavfi","-i","sine=frequency=440:sample_rate=48000:duration=1","-c:v",video,"-c:a",audio]);
        if ext=="mp4" { cmd.args(["-movflags","+faststart","-g","3"]); }
        let out=cmd.arg(&input).output().unwrap();assert!(out.status.success(),"{}",String::from_utf8_lossy(&out.stderr));
        let reference=std::process::Command::new(&ff).args(["-v","error","-nostdin","-i"]).arg(&input)
            .args(["-map","0:a:0","-f","f32le","-ac","2","-ar","48000","-"]).output().unwrap();
        assert!(reference.status.success(),"{}",String::from_utf8_lossy(&reference.stderr));
        let samples:Vec<f32>=reference.stdout.chunks_exact(4).map(|s|f32::from_le_bytes(s.try_into().unwrap())).collect();
        assert!(samples.len()>48_256);
        let bytes=std::fs::read(&input).unwrap();
        let original=probe_packets(&probe,&input);
        assert!(!original.is_empty());
        for gap in [1u64<<31,1u64<<32,1u64<<36] {
            let path=dir.path().join(format!("{ext}-{gap}.{ext}"));
            if ext=="mp4" {sparse_mp4(&bytes,&path,gap);} else {sparse_mkv(&bytes,&path,gap);}
            let name=path.to_str().unwrap();
            let (kind, backing)=Storage::read_local(name,||false,|head,_|unsafe{redux_direct_kind(head.as_ptr(),head.len())}).unwrap();
            assert!(matches!(backing,Backing::Mapped{..}));
            let direct=match kind {1=>crate::demux_mp4::direct_timed(&backing),2=>crate::demux_mkv::direct(&backing),_=>None}.expect("native direct reader must accept sparse file");
            assert_eq!(direct.streams.len(),2);
            let mut actual: Vec<_>=direct.index.packets.iter().map(|p| {
                assert!(p.payload.is_none());
                // FFprobe's Matroska pos is the block header, not frame payload:
                // this generated fixture has one-byte track, timecode and flags.
                let pos=if ext=="mkv" {p.offset.checked_sub(4).unwrap()} else {p.offset};
                (p.stream,pos as u64,p.size,crc32(&backing[p.offset..p.offset+p.size]))
            }).collect();actual.sort_unstable();
            assert!(actual.iter().all(|r|r.1>gap),"packet offsets not shifted");
            let added=if ext=="mp4" {
                let ftyp=u32::from_be_bytes(bytes[..4].try_into().unwrap()) as usize;
                let moov=u32::from_be_bytes(bytes[ftyp..ftyp+4].try_into().unwrap()) as usize;
                gap+(rewrite_mp4_boxes(&bytes[ftyp..ftyp+moov],0).len()-moov) as u64
            } else {gap};
            let expected:Vec<_>=original.iter().map(|&(stream,pos,size,hash)|(stream,pos+added,size,hash)).collect();
            assert_eq!(actual,expected,"{ext} {gap} packet index");
            let storage=Storage::from_index(direct.index,backing).unwrap();
            assert!(storage.audio_packet(0).is_some());
            drop(storage);
            let token=crate::decode::Cancel::default();
            let mut decoder=crate::decode::Decoder::open_media(name,&token,false).unwrap();
            assert!(decoder.direct_reader(),"{ext} {gap} used fallback");
            assert!(OpenOptions::new().write(true).open(&path).is_err(),"decoder lost mapping lock");
            decoder.seek(500).unwrap();
            let mut decoded=Vec::new(); let mut first_timestamp=None;
            while decoded.len()<30_000 {
                match decoder.next_frame().unwrap() {
                    Some(crate::decode::Frame::Audio{samples,timestamp_ms}) => { first_timestamp.get_or_insert(timestamp_ms); decoded.extend(samples); },
                    Some(_) => (),
                    None => break,
                }
            }
            let timestamp=first_timestamp.expect("seek audio missing");
            assert!(timestamp>=0 && timestamp<=500, "invalid seek preroll timestamp {timestamp}");
            // Matroska exposes packet preroll and millisecond timestamps; its
            // first PCM packet can start between millisecond boundaries. Find
            // that boundary in the independent reference within one ms, then
            // check the exact requested 500 ms samples as well.
            let approx=(timestamp as usize)*96;
            let start=approx.saturating_sub(96) & !1;
            let end=(approx+96).min(samples.len().saturating_sub(256)) & !1;
            assert!(decoded.len()>=256 && start<=end);
            let best=(start..=end).step_by(2).min_by(|&a,&b| {
                let error=|pos:usize| decoded[..256].iter().zip(&samples[pos..pos+256]).map(|(x,y)| (x-y).abs()).sum::<f32>();
                error(a).total_cmp(&error(b))
            }).unwrap();
            for (i,(actual,expected)) in decoded[..256].iter().zip(&samples[best..best+256]).enumerate() {
                assert!((actual-expected).abs()<0.00001,"{ext} {gap} preroll sample {i}: {actual} != {expected}; timestamp={timestamp}");
            }
            assert!(best<=48_000,"seek starts after target");
            let target=48_000-best;
            assert!(decoded.len()>=target+256,"seek stopped before requested target");
            for (i,(actual,expected)) in decoded[target..target+256].iter().zip(&samples[48_000..48_256]).enumerate() {
                assert!((actual-expected).abs()<0.00001,"{ext} {gap} target sample {i}: {actual} != {expected}");
            }
            token.cancel(); assert!(decoder.seek(0).is_err());
            drop(decoder);
            let f=OpenOptions::new().write(true).open(&path).unwrap(); f.set_len(16).unwrap(); drop(f);
            assert!(Storage::read_local(name,||false,|head,_| unsafe {redux_direct_kind(head.as_ptr(),head.len())})
                .and_then(|(k,b)|match k {1=>crate::demux_mp4::direct_timed(&b),2=>crate::demux_mkv::direct(&b),_=>None}).is_none(),"truncated stream accepted");
        }
    }
}
