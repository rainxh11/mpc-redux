//! Player-owned decoded menu subpicture; format parsing and blending live in Blood.
use super::{GEOMETRY,highlight};
use std::cell::Cell;
unsafe extern "C" {
    fn redux_disc_menu_spu_continuation(previous:*const u8,n:usize,current:*const u8,m:usize)->u32;
    fn redux_disc_menu_spu_pts(p:*const u8,n:usize)->u64;
    fn redux_disc_menu_spu_fragment_end(p:*const u8,n:usize)->u64;
    fn redux_vobsub_extract(p:*const u8,n:usize,wanted:u64,out:*mut u8,cap:usize)->u64;
    fn redux_vobsub_decode(p:*const u8,n:usize,out:*mut u8,cap:usize)->u64;
    fn redux_disc_menu_spu_blend(p:*const u8,n:usize,clut:*const u32,cn:usize,sw:u64,sh:u64,rect:*const u32,rn:usize,control:u32,dst:*mut u8,dn:usize,dw:u64,dh:u64)->i32;
}
#[derive(Clone,PartialEq,Eq)]
pub(in super::super) struct Frame { pixels:Vec<u8>, start:i64, end:Option<i64> }
fn field(bytes:&[u8],offset:usize)->Option<u64> {Some(u64::from_le_bytes(bytes.get(offset..offset+8)?.try_into().ok()?))}
pub(in super::super) fn absent(bytes:&[u8])->bool {
    unsafe{redux_disc_menu_spu_pts(bytes.as_ptr(),bytes.len())==0}
}
pub(in super::super) fn status(bytes:&[u8])->i32 {
    match unsafe{redux_disc_menu_spu_pts(bytes.as_ptr(),bytes.len())} {0=>0,u64::MAX=>-1,_=>1}
}
pub(in super::super) fn fragment_end(bytes:&[u8])->Option<usize> {
    let end=usize::try_from(unsafe{redux_disc_menu_spu_fragment_end(bytes.as_ptr(),bytes.len())}).ok()?;
    (end>0 && end<=bytes.len()).then_some(end)
}
pub(in super::super) fn continues(previous:&[u8],current:&[u8])->bool {
    unsafe{redux_disc_menu_spu_continuation(previous.as_ptr(),previous.len(),current.as_ptr(),current.len())==1}
}
pub(in super::super) fn decode(bytes:&[u8],base:u32)->Option<Frame> {
    let pts=unsafe{redux_disc_menu_spu_pts(bytes.as_ptr(),bytes.len())};
    if pts==0 || pts==u64::MAX{return None}
    let mut packet=vec![0u8;65535];
    let n=unsafe{redux_vobsub_extract(bytes.as_ptr(),bytes.len(),0,packet.as_mut_ptr(),packet.len())};
    let n=usize::try_from(n).ok()?;if n<4 || n>packet.len(){return None}packet.truncate(n);
    let mut pixels=vec![0u8;72+4_194_304];
    let n=unsafe{redux_vobsub_decode(packet.as_ptr(),packet.len(),pixels.as_mut_ptr(),pixels.len())};
    let n=usize::try_from(n).ok()?;if n<72 || n>pixels.len(){return None}pixels.truncate(n);
    let relative=((pts-1) as u32).wrapping_sub(base) as i32 as i64 / 90;
    let start=relative.checked_add(i64::try_from(field(&pixels,32)?).ok()?)?;
    let stop=field(&pixels,40)?;
    let end=if stop==u64::MAX {None}else{Some(relative.checked_add(i64::try_from(stop).ok()?)?)};
    if end.is_some_and(|end|end<start) {return None}
    Some(Frame{pixels,start,end})
}
pub(super) fn overlay(pts:i64,width:u32,height:u32,bgra:&mut [u8])->bool {
    let Some(g)=GEOMETRY.with(Cell::get) else{return false};
    let Some(h)=highlight() else{return false};
    if h.color_group==0{return false}
    let rect=[h.left,h.top,h.right,h.bottom];
    super::super::nav::with_spu(|f,clut| {
        if pts<f.start || f.end.is_some_and(|end|pts>=end){return false}
        unsafe{redux_disc_menu_spu_blend(f.pixels.as_ptr(),f.pixels.len(),clut.as_ptr(),clut.len(),g.source_width as u64,g.source_height as u64,rect.as_ptr(),rect.len(),h.color_control,bgra.as_mut_ptr(),bgra.len(),width as u64,height as u64)!=0}
    }).unwrap_or(false)
}


#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn selected_palette_composes_and_malformed_frame_is_atomic() {
        let mut f=vec![0u8;74];
        for (i,v) in [0u64,0,2,1,0,u64::MAX,0,0,0].iter().enumerate(){f[i*8..i*8+8].copy_from_slice(&v.to_le_bytes());}
        f[72]=1;f[73]=1;
        let mut clut=[0u32;16];clut[0]=0x00108080;clut[1]=0x00d29210;
        let rect=[0u32,0,0,0];let mut pixels=[0u8;8];
        let call=|frame:&[u8],out:&mut [u8]| unsafe {redux_disc_menu_spu_blend(frame.as_ptr(),frame.len(),clut.as_ptr(),16,2,1,rect.as_ptr(),4,0x001000f0,out.as_mut_ptr(),out.len(),2,1)};
        assert_eq!(call(&f,&mut pixels),1);
        assert!(pixels[0]<8 && pixels[1]>245 && pixels[2]>245 && pixels[3]==255, "{pixels:?}");
        assert_eq!(&pixels[4..],&[0,0,0,0]);
        f[73]=4;let before=pixels;assert_eq!(call(&f,&mut pixels),0);assert_eq!(before,pixels);
    }
    #[test]
    fn later_cell_reuses_only_a_proven_continuous_menu_highlight() {
        let packed = include_bytes!("../tests/fixtures/dvd-links.zlib");
        let assets = miniz_oxide::inflate::decompress_to_vec_zlib_with_limit(packed, 1 << 20).unwrap();
        let ifo = u32::from_le_bytes(assets[..4].try_into().unwrap()) as usize;
        let vob = &assets[ifo+8..];
        // Find the cell-2 DSI, then its preceding contiguous cell in the
        // same video object. Sector numbers can change on regeneration.
        let nav = vob.chunks_exact(2048).enumerate()
            .filter(|(_, s)| s[1024..1031] == [0,0,1,191,3,250,1]).collect::<Vec<_>>();
        let &(at, sector) = nav.iter().find(|(_, s)| s[1058] == 2).unwrap();
        let start = nav.iter().find(|(_, s)| s[1055..1057] == sector[1055..1057]).unwrap().0;
        let prior = &vob[start*2048..at*2048];
        assert!(!absent(prior));
        assert!(absent(sector));
        assert!(continues(prior, sector));
        for status in [2u16,3] {
            let mut continuation=sector.to_vec();
            continuation[45+96..45+98].copy_from_slice(&status.to_be_bytes());
            assert!(continues(prior,&continuation));
            continuation[45+105]^=1;
            assert!(!continues(prior,&continuation));
        }
        assert!(!continues(&prior[1..], sector));
        assert!(!continues(&prior[..prior.len()-2048], sector));
        assert!(!continues(prior, &sector[..2047]));
        for byte in [45+12, 45+98, 45+102, 1024+5, 1031+4, 1031+25, 1031+27] {
            let mut invalid = sector.to_vec();
            invalid[byte] ^= 1;
            assert!(!continues(prior, &invalid), "invalid NAV field {byte}");
        }
    }
    #[test]
    fn malformed_pes_has_no_timestamp() {
        let bad=[0,0,1,189,0,9,128,128,5,0,0,0,0,0,32];
        assert_eq!(unsafe{redux_disc_menu_spu_pts(bad.as_ptr(),bad.len())},u64::MAX);
    }
}

