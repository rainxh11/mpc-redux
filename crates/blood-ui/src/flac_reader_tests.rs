//! Headless synthetic native FLAC indexing, sample seek and bitwise PCM tests.
use std::{fs, path::{Path,PathBuf}, process::Command};
unsafe extern "C" {
    fn redux_flac_decode_probe(info:*const u8, info_len:usize, packet:*const u8, packet_len:usize, meta:*mut u64, meta_len:usize)->i64;
    fn redux_flac_decode_frame(info:*const u8, info_len:usize, packet:*const u8, packet_len:usize, output:*mut f32, output_len:usize, scratch:*mut u8, scratch_len:usize, meta:*mut u64, meta_len:usize)->i64;
    fn redux_flac_decode_seek(info:*const u8, info_len:usize, packet:*const u8, packet_len:usize, target:u64, output:*mut f32, output_len:usize, scratch:*mut u8, scratch_len:usize, meta:*mut u64, meta_len:usize)->i64;
}
fn command(c:&mut Command) { let out=c.output().expect("FFmpeg must be installed for FLAC reader tests"); assert!(out.status.success(),"{}",String::from_utf8_lossy(&out.stderr)); }
fn crc8(bytes:&[u8])->u8 {let mut crc=0u8;for &b in bytes{crc^=b;for _ in 0..8{crc=if crc&128!=0{(crc<<1)^7}else{crc<<1};}}crc}
fn crc16(bytes:&[u8])->u16 {let mut crc=0u16;for &b in bytes{crc^=(b as u16)<<8;for _ in 0..8{crc=if crc&0x8000!=0{(crc<<1)^0x8005}else{crc<<1};}}crc}
fn coded(v:u64)->Vec<u8>{ if v<128{vec![v as u8]}else{assert!(v<2048);vec![0xc0|(v>>6) as u8,0x80|(v&63) as u8]} }
fn variable_stream()->Vec<u8>{
    let blocks=[160usize,220,128];let total:usize=blocks.iter().sum();let mut info=[0u8;34];info[..2].copy_from_slice(&128u16.to_be_bytes());info[2..4].copy_from_slice(&220u16.to_be_bytes());
    let packed=(48000u64<<44)|(1u64<<41)|(15u64<<36)|total as u64;info[10..18].copy_from_slice(&packed.to_be_bytes());
    let mut file=b"fLaC\x80\0\0\x22".to_vec();file.extend(info);let mut start=0usize;
    for frames in blocks {let mut pkt=vec![0xff,0xf9,0x60,0x18];pkt.extend(coded(start as u64));pkt.push((frames-1) as u8);pkt.push(crc8(&pkt));
        for channel in 0..2 {pkt.push(2);for i in 0..frames {let value=(((start+i)*401+channel*7001)%60001) as i32-30000;pkt.extend((value as i16).to_be_bytes());}}
        pkt.extend(crc16(&pkt).to_be_bytes());file.extend(pkt);start+=frames;
    }
    file
}
fn dir()->PathBuf { let root=option_env!("CARGO_MANIFEST_DIR").and_then(|p|Path::new(p).parent()?.parent()).map(Path::to_path_buf).unwrap_or_else(||std::env::current_dir().unwrap());let p=root.join(".cache/blood-flac-seeking");fs::create_dir_all(&p).unwrap();p }
fn decode_reference(file:&Path, dst:&Path)->Vec<f32> {
    command(Command::new("ffmpeg").args(["-v","error","-y","-i"]).arg(file).args(["-f","f32le","-c:a","pcm_f32le"]).arg(dst));
    fs::read(dst).unwrap().chunks_exact(4).map(|v|f32::from_le_bytes(v.try_into().unwrap())).collect()
}
fn inspect_packets(data:&[u8], expected:&[f32], targets:&[u64]) {
    let format=crate::demux_lossless::format(data).expect("native index should accept FLAC");assert_eq!(format.codec,"flac");let index=crate::demux_lossless::parse(data).unwrap();let channels=format.channels as usize;let depth=format.bits as usize;let mut reference_at=0usize;let mut packet_ranges=Vec::new();
    for row in &index.packets {
        let packet=&data[row.offset..row.offset+row.size];let info=&format.extradata;let mut m=[0u64;6];let frames=unsafe{redux_flac_decode_probe(info.as_ptr(),info.len(),packet.as_ptr(),packet.len(),m.as_mut_ptr(),m.len())};
        assert!(frames>0);assert_eq!(m[0],frames as u64);assert_eq!(m[1],channels as u64);assert_eq!(m[2],depth as u64);assert_eq!(m[3],format.sample_rate as u64);assert_eq!(m[4],(reference_at/channels) as u64);assert_eq!(m[5],m[4]+frames as u64);
        let count=frames as usize*channels;let mut full=vec![0f32;count];let mut scratch=vec![0u8;count*((depth+7)/8)];
        assert_eq!(unsafe{redux_flac_decode_frame(info.as_ptr(),info.len(),packet.as_ptr(),packet.len(),full.as_mut_ptr(),full.len(),scratch.as_mut_ptr(),scratch.len(),m.as_mut_ptr(),m.len())},frames);
        assert!(full.iter().zip(&expected[reference_at..reference_at+count]).all(|(a,b)|a.to_bits()==b.to_bits()));reference_at+=count;packet_ranges.push((m[4],m[5],row.offset,row.size));
    }
    assert_eq!(reference_at,expected.len());
    for &target in targets {
        let &(first,end,offset,size)=packet_ranges.iter().find(|&&(a,b,_,_)|a<=target&&target<b).expect("seek target in indexed frame");let info=&format.extradata;let packet=&data[offset..offset+size];let remain=(end-target) as usize;let mut out=vec![0.0;remain*channels];let mut scratch=vec![0u8;(end-first) as usize*channels*((depth+7)/8)];let mut meta=[0u64;6];
        let n=unsafe{redux_flac_decode_seek(info.as_ptr(),info.len(),packet.as_ptr(),packet.len(),target,out.as_mut_ptr(),out.len(),scratch.as_mut_ptr(),scratch.len(),meta.as_mut_ptr(),meta.len())};assert_eq!(n,remain as i64);assert_eq!((meta[4],meta[5]),(first,end));assert!(out.iter().zip(&expected[target as usize*channels..end as usize*channels]).all(|(a,b)|a.to_bits()==b.to_bits()));
        out.fill(0.125);scratch.fill(123);let short=unsafe{redux_flac_decode_seek(info.as_ptr(),info.len(),packet.as_ptr(),packet.len(),target,out.as_mut_ptr(),out.len()-1,scratch.as_mut_ptr(),scratch.len(),meta.as_mut_ptr(),meta.len())};assert_eq!(short,-2);assert!(out.iter().all(|&x|x==0.125));assert!(scratch.iter().all(|&x|x==123));let mut corrupt=packet.to_vec();let last=corrupt.len()-1;corrupt[last]^=1;let invalid_crc=unsafe{redux_flac_decode_seek(info.as_ptr(),info.len(),corrupt.as_ptr(),corrupt.len(),target,out.as_mut_ptr(),out.len(),scratch.as_mut_ptr(),scratch.len(),meta.as_mut_ptr(),meta.len())};assert_eq!(invalid_crc,-1);assert!(out.iter().all(|&x|x==0.125));assert!(scratch.iter().all(|&x|x==123));if first>0 {let before=unsafe{redux_flac_decode_seek(info.as_ptr(),info.len(),packet.as_ptr(),packet.len(),first-1,out.as_mut_ptr(),out.len(),scratch.as_mut_ptr(),scratch.len(),meta.as_mut_ptr(),meta.len())};assert_eq!(before,-3);assert!(out.iter().all(|&x|x==0.125));assert!(scratch.iter().all(|&x|x==123));}let invalid=unsafe{redux_flac_decode_seek(info.as_ptr(),info.len(),packet.as_ptr(),packet.len(),end,out.as_mut_ptr(),out.len(),scratch.as_mut_ptr(),scratch.len(),meta.as_mut_ptr(),meta.len())};assert_eq!(invalid,-3);assert!(out.iter().all(|&x|x==0.125));assert!(scratch.iter().all(|&x|x==123));
    }
}
#[test]
#[ignore = "requires FFmpeg"]
fn variable_block_index_and_exact_sample_seeks_match_ffmpeg() {
    let d=dir();let file=d.join("variable.flac");let raw=d.join("variable.f32");let bytes=variable_stream();fs::write(&file,&bytes).unwrap();let expected=decode_reference(&file,&raw);assert_eq!(expected.len(),508*2);
    inspect_packets(&bytes,&expected,&[0,1,159,160,161,379,380,507,200,0]);
    let index=crate::demux_lossless::parse(&bytes).unwrap();let row=index.packets.last().unwrap();let packet=&bytes[row.offset..row.offset+row.size];let mut info=bytes[8..42].to_vec();info[13]&=0xf0;info[14..18].fill(0);let mut m=[0u64;6];let mut out=vec![0.0f32;256];let mut scratch=vec![0u8;512];let n=unsafe{redux_flac_decode_seek(info.as_ptr(),info.len(),packet.as_ptr(),packet.len(),380,out.as_mut_ptr(),out.len(),scratch.as_mut_ptr(),scratch.len(),m.as_mut_ptr(),m.len())};assert_eq!(n,128);assert_eq!((m[4],m[5]),(380,508));assert!(out.iter().zip(&expected[760..]).all(|(a,b)|a.to_bits()==b.to_bits()));
}
#[test]
#[ignore = "requires FFmpeg"]
fn ffmpeg_fixed_blocks_mono_and_stereo_restart() {
    let d=dir();for (channels,rate) in [(1usize,44100u32),(2,48000)] {let input=d.join(format!("fixed{channels}.raw"));let file=d.join(format!("fixed{channels}.flac"));let decoded=d.join(format!("fixed{channels}.f32"));let frames=12567usize;let mut pcm=Vec::new();for i in 0..frames{for c in 0..channels{let n=(((i*97+c*311)%60001) as i32-30000) as i16;pcm.extend(n.to_le_bytes());}}fs::write(&input,pcm).unwrap();
      command(Command::new("ffmpeg").args(["-v","error","-y","-f","s16le","-ar",&rate.to_string(),"-ac",&channels.to_string(),"-i"]).arg(&input).args(["-c:a","flac","-compression_level","8","-metadata","title=Synthetic"]).arg(&file));
      let expected=decode_reference(&file,&decoded);assert_eq!(expected.len(),frames*channels);let bytes=fs::read(file).unwrap();inspect_packets(&bytes,&expected,&[0,1,4095,4096,7777,(frames-1) as u64,0]);
    }
}






