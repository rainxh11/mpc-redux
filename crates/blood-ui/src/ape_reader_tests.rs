//! A minimal, generated APE 3.97 stream. The first frame is silent, the
//! last has a nonzero stereo residual, so losing it on seek is observable.
use super::*;
use std::fs;

fn fixture(version:u16) -> Vec<u8> {
    let mut file=b"MAC ".to_vec();
    for word in [version,2000,32,2] {file.extend(word.to_le_bytes())}
    for word in [48000u32,0,0,2,1,40,57] {file.extend(word.to_le_bytes())}
    // 294912 zero pairs with the silence flags, then one (0,1) pair.
    // CRCs are the high 31 bits of the CRC32 of each decoded sample block.
    let mut data=vec![0;36];
    data[..4].copy_from_slice(&0xfa48b324u32.to_be_bytes());
    data[4..8].copy_from_slice(&3u32.to_be_bytes());
    data[17..21].copy_from_slice(&0x1c2ff72eu32.to_be_bytes());
    let residual=(((1u32<<15)*14824>>9)+1)*2;
    data[22..26].copy_from_slice(&residual.to_be_bytes());
    for word in data.chunks_exact(4) {file.extend(word.iter().rev())}
    file
}

fn decode(decoder:&mut Decoder) -> Result<Vec<f32>,String> {
    let mut pcm=vec![];
    while let Some(frame)=decoder.next_frame()? {
        let Frame::Audio{samples,..}=frame else {panic!("unexpected non-audio frame")};
        pcm.extend(samples);
        assert!(pcm.len()<=2*294913);
    }
    Ok(pcm)
}

#[test]
fn independent_frames_and_crc_are_checked_before_direct_ape_playback() {
    let _rt=crate::BloodThread::enter().unwrap();
    let media=crate::fixtures::Media::path("two-frames.ape");
    let path=media.0.to_str().unwrap();
    let mut expected=vec![0.0;294913*2];
    *expected.last_mut().unwrap()=1.0/32768.0;
    for version in [3970,3971] {
        fs::write(path,fixture(version)).unwrap();
        let mut decoder=Decoder::open_media(path,&Cancel::default(),false).unwrap();
        assert_eq!(decoder.direct_reader(), version==3970);
        assert!(decode(&mut decoder).unwrap()==expected);
        if version==3970 {
            for target in [6144,1,1000,6143,6144,0] {
                decoder.seek(target).unwrap();
                let samples=decode(&mut decoder).unwrap();
                let reference=&expected[target as usize*96..];
                assert_eq!(samples.len(),reference.len(),"{target} ms");
                assert!(samples==reference,"seek to {target} ms changed PCM");
            }
        }
    }
    let mut damaged=fixture(3970);
    damaged[40]^=1;
    fs::write(path,damaged).unwrap();
    if let Ok(mut decoder)=Decoder::open_media(path,&Cancel::default(),false) {
        assert!(!decoder.direct_reader());
        assert!(decode(&mut decoder).is_err());
    }
}
