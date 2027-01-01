//! Bounded HDR YCbCr 4:2:0 conversion for a caller-provided decoded frame.
//! Call on a Blood-registered thread. This does not discover or decode media.
unsafe extern "C" {
    fn redux_color_convert_frame(y:*const u8,yn:usize,u:*const u8,un:usize,v:*const u8,vn:usize,dst:*mut u8,dstn:usize,width:u32,height:u32,ypitch:u32,upitch:u32,vpitch:u32,layout:u32,transfer:u32,primaries:u32,matrix:u32,range:u32,mastering_min:f64,mastering_max:f64,target_peak:f64,dither:u32)->u32;
}
#[derive(Clone,Copy,Debug,PartialEq,Eq)] pub enum Transfer { Pq, Hlg }
#[derive(Clone,Copy,Debug,PartialEq,Eq)] pub enum Primaries { Bt709, Bt2020 }
#[derive(Clone,Copy,Debug,PartialEq,Eq)] pub enum Matrix { Bt709, Bt2020NonConstant }
#[derive(Clone,Copy,Debug,PartialEq,Eq)] pub enum Range { Full, Limited }
#[derive(Clone,Copy,Debug)] pub struct Metadata {
    pub transfer:Transfer, pub primaries:Primaries, pub matrix:Matrix, pub range:Range,
    /// Mastering display minimum in nits; validated but not used as a black offset.
    pub mastering_min_nits:f64,
    /// PQ mastering peak, or HLG reference display peak, in nits.
    pub mastering_max_nits:f64,
    pub target_peak_nits:f64,
    /// Apply deterministic 4x4 ordered dither to the final 8-bit quantization.
    pub dither:bool,
}
pub enum Planes<'a> {
    P012 { y:&'a [u8], uv:&'a [u8], y_pitch:u32, uv_pitch:u32 },
    Yuv420p12Le { y:&'a [u8], u:&'a [u8], v:&'a [u8], y_pitch:u32, u_pitch:u32, v_pitch:u32 },
    P010 { y:&'a [u8], uv:&'a [u8], y_pitch:u32, uv_pitch:u32 },
    Yuv420p10Le { y:&'a [u8], u:&'a [u8], v:&'a [u8], y_pitch:u32, u_pitch:u32, v_pitch:u32 },
}
fn covers(data:&[u8],pitch:u32,rows:u32,row_bytes:usize)->bool {
    if (pitch as usize)<row_bytes || rows==0 { return false }
    (rows as usize-1).checked_mul(pitch as usize).and_then(|v|v.checked_add(row_bytes)).is_some_and(|required|required<=data.len())
}
/// Convert to tightly packed, opaque BGRA8 using sRGB transfer and BT.709 primaries.
pub fn to_bgra(width:u32,height:u32,planes:Planes<'_>,meta:Metadata)->Result<Vec<u8>,String> {
    if width==0 || height==0 || width>8192 || height>8192 || u64::from(width)*u64::from(height)>16_777_216 {return Err("Invalid or oversized HDR frame dimensions.".into())}
    if !meta.mastering_min_nits.is_finite() || !meta.mastering_max_nits.is_finite() || !meta.target_peak_nits.is_finite() || !(0.0..=10.0).contains(&meta.mastering_min_nits) || !(100.0..=10000.0).contains(&meta.mastering_max_nits) || !(50.0..=1000.0).contains(&meta.target_peak_nits) || meta.mastering_max_nits<meta.target_peak_nits || meta.mastering_min_nits>=meta.target_peak_nits {return Err("Invalid mastering or target luminance.".into())}
    let cw=(width+1)/2;let ch=(height+1)/2;
    let (y,u,v,yp,up,vp,layout)=match planes {
        Planes::P012{y,uv,y_pitch,uv_pitch}=>(y,uv,&[][..],y_pitch,uv_pitch,0,2),
        Planes::Yuv420p12Le{y,u,v,y_pitch,u_pitch,v_pitch}=>(y,u,v,y_pitch,u_pitch,v_pitch,3),
        Planes::P010{y,uv,y_pitch,uv_pitch}=>(y,uv,&[][..],y_pitch,uv_pitch,0,0),
        Planes::Yuv420p10Le{y,u,v,y_pitch,u_pitch,v_pitch}=>(y,u,v,y_pitch,u_pitch,v_pitch,1),
    };
    if !covers(y,yp,height,width as usize*2) || !covers(u,up,ch,cw as usize*if layout%2==0 {4}else{2}) || (layout%2==1 && !covers(v,vp,ch,cw as usize*2)) {return Err("HDR planes or row pitches are too short.".into())}
    let mut out=vec![0u8;width as usize*height as usize*4];
    let transfer=match meta.transfer {Transfer::Pq=>16,Transfer::Hlg=>18};let primaries=match meta.primaries {Primaries::Bt709=>1,Primaries::Bt2020=>9};let matrix=match meta.matrix {Matrix::Bt709=>1,Matrix::Bt2020NonConstant=>9};let range=match meta.range {Range::Full=>0,Range::Limited=>1};
    let ok=unsafe{redux_color_convert_frame(y.as_ptr(),y.len(),u.as_ptr(),u.len(),v.as_ptr(),v.len(),out.as_mut_ptr(),out.len(),width,height,yp,up,vp,layout,transfer,primaries,matrix,range,meta.mastering_min_nits,meta.mastering_max_nits,meta.target_peak_nits,meta.dither.into())};
    if ok!=1 {return Err("Blood HDR conversion rejected the frame or a 10/12-bit sample.".into())}Ok(out)
}

#[cfg(test)] mod tests {
 use super::*;
 #[test]
 #[ignore="requires pinned FFmpeg HEVC encoder"]
 fn hevc_10bit_decode_uses_blood_planes_and_matches_unpacked_reference() {
    use crate::decode::{Cancel,Decoder,Frame};
    let _runtime=crate::BloodThread::enter().unwrap();
    for (name,transfer) in [("smpte2084",Transfer::Pq),("arib-std-b67",Transfer::Hlg)] {
        let file=crate::fixtures::Media::new(&format!("hdr-{name}.mkv"),&[
            "-f","lavfi","-i","testsrc2=size=192x112:rate=25:duration=0.12,format=yuv420p10le",
            "-c:v","libx265","-preset","ultrafast","-x265-params",
            &format!("log-level=error:pools=none:frame-threads=1:keyint=1:bframes=0:colorprim=9:transfer={}:colormatrix=9:range=limited", if transfer==Transfer::Pq {16} else {18}),
            "-color_trc",name,"-color_primaries","bt2020","-colorspace","bt2020nc","-color_range","tv"
        ]);
        let raw=std::process::Command::new(std::env::var_os("REDUX_TEST_FFMPEG").unwrap())
            .args(["-nostdin","-loglevel","error","-threads","1","-i"]).arg(&file.0)
            .args(["-pix_fmt","yuv420p10le","-c:v","rawvideo","-threads","1","-f","rawvideo","-"])
            .output().unwrap();
        assert!(raw.status.success(),"{}",String::from_utf8_lossy(&raw.stderr));
        const N:usize=192*112;
        assert_eq!(raw.stdout.len(),3*3*N);
        let hw=std::env::var("REDUX_D3D11VA").as_deref()==Ok("1");
        let mut decoder=Decoder::open_media(file.0.to_str().unwrap(),&Cancel::default(),hw).unwrap();
        for (i,planes) in raw.stdout.chunks_exact(3*N).enumerate() {
            let Some(Frame::Video{timestamp_ms,width,height,bgra})=decoder.next_frame().unwrap() else{panic!("missing frame {i}")};
            assert_eq!((timestamp_ms,width,height),(i as i64*40,192,112));
            assert_eq!(decoder.native_video(),Some("Blood HDR"),"{name} frame {i}");
            let expected=to_bgra(width,height,Planes::Yuv420p10Le{
                y:&planes[..2*N],u:&planes[2*N..5*N/2],v:&planes[5*N/2..],
                y_pitch:384,u_pitch:192,v_pitch:192
            },Metadata{dither:true,..metadata(transfer)}).unwrap();
            assert_eq!(bgra.len(),expected.len());
            let diff=bgra.iter().zip(&expected).map(|(x,y)|x.abs_diff(*y)).max().unwrap();
            assert!(diff<=1,"{name} frame {i} max difference {diff}");
        }
        assert!(decoder.next_frame().unwrap().is_none());
    }
 }
 #[test]
 #[ignore="requires pinned FFmpeg HEVC encoder"]
 fn hevc_12bit_decode_uses_blood_planes_and_matches_unpacked_reference() {
    use crate::decode::{Cancel,Decoder,Frame};
    let _runtime=crate::BloodThread::enter().unwrap();
    for (name,transfer) in [("smpte2084",Transfer::Pq),("arib-std-b67",Transfer::Hlg)] {
        let file=crate::fixtures::Media::new(&format!("hdr12-{name}.mkv"),&[
            "-f","lavfi","-i","testsrc2=size=192x112:rate=25:duration=0.12,format=yuv420p12le",
            "-c:v","libx265","-preset","ultrafast","-x265-params",
            &format!("log-level=error:pools=none:frame-threads=1:keyint=1:bframes=0:colorprim=9:transfer={}:colormatrix=9:range=limited", if transfer==Transfer::Pq {16} else {18}),
            "-color_trc",name,"-color_primaries","bt2020","-colorspace","bt2020nc","-color_range","tv"
        ]);
        let raw=std::process::Command::new(std::env::var_os("REDUX_TEST_FFMPEG").unwrap())
            .args(["-nostdin","-loglevel","error","-threads","1","-i"]).arg(&file.0)
            .args(["-pix_fmt","yuv420p12le","-c:v","rawvideo","-threads","1","-f","rawvideo","-"])
            .output().unwrap();
        assert!(raw.status.success(),"{}",String::from_utf8_lossy(&raw.stderr));
        const N:usize=192*112;
        assert_eq!(raw.stdout.len(),3*3*N);
        let hw=std::env::var("REDUX_D3D11VA").as_deref()==Ok("1");
        let mut decoder=Decoder::open_media(file.0.to_str().unwrap(),&Cancel::default(),hw).unwrap();
        for (i,planes) in raw.stdout.chunks_exact(3*N).enumerate() {
            let Some(Frame::Video{timestamp_ms,width,height,bgra})=decoder.next_frame().unwrap() else{panic!("missing frame {i}")};
            assert_eq!((timestamp_ms,width,height),(i as i64*40,192,112));
            assert_eq!(decoder.native_video(),Some("Blood HDR"),"{name} frame {i}");
            let expected=to_bgra(width,height,Planes::Yuv420p12Le{
                y:&planes[..2*N],u:&planes[2*N..5*N/2],v:&planes[5*N/2..],
                y_pitch:384,u_pitch:192,v_pitch:192
            },Metadata{dither:true,..metadata(transfer)}).unwrap();
            assert_eq!(bgra.len(),expected.len());
            let diff=bgra.iter().zip(&expected).map(|(x,y)|x.abs_diff(*y)).max().unwrap();
            assert!(diff<=1,"{name} frame {i} max difference {diff}");
        }
        assert!(decoder.next_frame().unwrap().is_none());
    }
 }
 unsafe extern "C" {fn blood_thread_enter()->i32;fn blood_thread_leave();}
 fn metadata(transfer:Transfer)->Metadata {Metadata{transfer,primaries:Primaries::Bt2020,matrix:Matrix::Bt2020NonConstant,range:Range::Limited,mastering_min_nits:0.005,mastering_max_nits:1000.0,target_peak_nits:100.0,dither:false}}
 #[test] fn color_vectors_range_and_mastering() {
    assert_eq!(unsafe{blood_thread_enter()},0);
    let y=[210,0];let u=[192,1];let v=[64,2];
    let render=|transfer|to_bgra(1,1,Planes::Yuv420p10Le{y:&y,u:&u,v:&v,y_pitch:2,u_pitch:2,v_pitch:2},metadata(transfer)).unwrap();
    assert_eq!(render(Transfer::Pq),[0,0,93,255]);assert_eq!(render(Transfer::Hlg),[0,34,106,255]);
    let black=[0,0];let neutral=[0,2];let mut m=metadata(Transfer::Pq);m.range=Range::Full;m.primaries=Primaries::Bt709;m.matrix=Matrix::Bt709;
    let make=|yy:&[u8],m|to_bgra(1,1,Planes::Yuv420p10Le{y:yy,u:&neutral,v:&neutral,y_pitch:2,u_pitch:2,v_pitch:2},m).unwrap();
    assert_eq!(make(&black,m),[0,0,0,255]);assert_eq!(make(&[255,3],m),[255,255,255,255]);
    let mid=[0,2];let a=make(&mid,m);m.mastering_max_nits=4000.0;let b=make(&mid,m);assert!(a[0]>b[0]);assert_eq!(a[0],a[1]);
    unsafe{blood_thread_leave()};
 }
 #[test] fn odd_dimensions_and_padded_chroma() {
    assert_eq!(unsafe{blood_thread_enter()},0);let mut y=vec![0u8;24];let mut p010_y=vec![0u8;24];let mut u=vec![0u8;12];let mut v=vec![0u8;12];let mut uv=vec![0u8;20];
    for row in 0..3 {for col in 0..3 {let n:u16=64+((row*3+col) as u16)*90;let o=row*8+col*2;y[o..o+2].copy_from_slice(&n.to_le_bytes());p010_y[o..o+2].copy_from_slice(&(n<<6).to_le_bytes());}}
    for row in 0..2 {for col in 0..2 {let at=row*6+col*2;u[at..at+2].copy_from_slice(&512u16.to_le_bytes());v[at..at+2].copy_from_slice(&512u16.to_le_bytes());let at2=row*10+col*4;uv[at2..at2+2].copy_from_slice(&(512u16<<6).to_le_bytes());uv[at2+2..at2+4].copy_from_slice(&(512u16<<6).to_le_bytes());}}
    let a=to_bgra(3,3,Planes::Yuv420p10Le{y:&y,u:&u,v:&v,y_pitch:8,u_pitch:6,v_pitch:6},metadata(Transfer::Hlg)).unwrap();
    let b=to_bgra(3,3,Planes::P010{y:&p010_y,uv:&uv,y_pitch:8,uv_pitch:10},metadata(Transfer::Hlg)).unwrap();assert_eq!(a,b);assert_eq!(a.len(),36);assert!(a.chunks_exact(4).all(|p|p[3]==255));
    assert!(to_bgra(3,3,Planes::P010{y:&p010_y,uv:&uv[..17],y_pitch:8,uv_pitch:10},metadata(Transfer::Hlg)).is_err());unsafe{blood_thread_leave()};
 }
 #[test] fn padded_planes_validation_and_layout_parity(){
    assert_eq!(unsafe{blood_thread_enter()},0);
    let y=[64,0,0,2,99,99, 0,2,172,3];let uv=[0,2,99,99];
    let p=to_bgra(2,2,Planes::Yuv420p10Le{y:&y,u:&uv,v:&uv,y_pitch:6,u_pitch:4,v_pitch:4},metadata(Transfer::Pq)).unwrap();assert_eq!(&p[..4],&[0,0,0,255]);assert_eq!(&p[12..],&[255,255,255,255]);
    let y2=[0,16,0,128,99,99, 0,128,0,235];let uv2=[0,128,0,128];let q=to_bgra(2,2,Planes::P010{y:&y2,uv:&uv2,y_pitch:6,uv_pitch:4},metadata(Transfer::Pq)).unwrap();assert_eq!(p,q);
    assert!(to_bgra(2,2,Planes::P010{y:&y2,uv:&uv2,y_pitch:3,uv_pitch:4},metadata(Transfer::Pq)).is_err());
    let bad=[0,4];assert!(to_bgra(1,1,Planes::Yuv420p10Le{y:&bad,u:&uv,v:&uv,y_pitch:2,u_pitch:2,v_pitch:2},metadata(Transfer::Hlg)).is_err());
    let mut m=metadata(Transfer::Pq);m.mastering_max_nits=f64::NAN;assert!(to_bgra(1,1,Planes::Yuv420p10Le{y:&y,u:&uv,v:&uv,y_pitch:2,u_pitch:2,v_pitch:2},m).is_err());unsafe{blood_thread_leave()};
 }
 #[test] fn synthetic_hdr_ramp_is_ordered_and_rejects_bad_metadata() {
    assert_eq!(unsafe{blood_thread_enter()},0);
    let y=[64,0, 128,0, 0,1, 0,2, 0,3, 172,3];let uv=[0,2, 0,2, 0,2];
    for transfer in [Transfer::Pq,Transfer::Hlg] {
        let m=metadata(transfer);
        let pixels=to_bgra(6,1,Planes::Yuv420p10Le{y:&y,u:&uv,v:&uv,y_pitch:12,u_pitch:6,v_pitch:6},m).unwrap();
        let levels:Vec<_>=pixels.chunks_exact(4).map(|p| {assert_eq!((p[0],p[1],p[2],p[3]),(p[0],p[0],p[0],255));p[0]}).collect();
        assert!(levels.windows(2).all(|pair|pair[0]<=pair[1]));assert_eq!(levels[0],0);assert_eq!(levels[5],255);
        let mut invalid=m;invalid.mastering_min_nits=f64::NAN;
        assert!(to_bgra(6,1,Planes::Yuv420p10Le{y:&y,u:&uv,v:&uv,y_pitch:12,u_pitch:6,v_pitch:6},invalid).is_err());
    }
    unsafe{blood_thread_leave()};
 }

 #[test] fn twelve_bit_layouts_odd_padded_ranges_and_invalid_samples() {
    assert_eq!(unsafe{blood_thread_enter()},0);
    let mut y=vec![0u8;24];let mut p=vec![0u8;24];let mut u=vec![0u8;12];let mut v=vec![0u8;12];let mut uv=vec![0u8;20];
    for row in 0..3 {for col in 0..3 {let n=257u16+(row*3+col) as u16*333;let off=row*8+col*2;y[off..off+2].copy_from_slice(&n.to_le_bytes());p[off..off+2].copy_from_slice(&(n<<4).to_le_bytes());}}
    for row in 0..2 {for col in 0..2 {let a=2049u16+(col as u16)*51;let b=2047u16-(row as u16)*71;let off=row*6+col*2;u[off..off+2].copy_from_slice(&a.to_le_bytes());v[off..off+2].copy_from_slice(&b.to_le_bytes());let off=row*10+col*4;uv[off..off+2].copy_from_slice(&(a<<4).to_le_bytes());uv[off+2..off+4].copy_from_slice(&(b<<4).to_le_bytes());}}
    for t in [Transfer::Pq,Transfer::Hlg] {for range in [Range::Full,Range::Limited] {
        let mut m=metadata(t);m.range=range;m.dither=true;
        let a=to_bgra(3,3,Planes::Yuv420p12Le{y:&y,u:&u,v:&v,y_pitch:8,u_pitch:6,v_pitch:6},m).unwrap();
        let b=to_bgra(3,3,Planes::P012{y:&p,uv:&uv,y_pitch:8,uv_pitch:10},m).unwrap();assert_eq!(a,b);
        assert!(to_bgra(3,3,Planes::P012{y:&p,uv:&uv[..17],y_pitch:8,uv_pitch:10},m).is_err());
    }}
    y[0]=0;y[1]=16;
    assert!(to_bgra(3,3,Planes::Yuv420p12Le{y:&y,u:&u,v:&v,y_pitch:8,u_pitch:6,v_pitch:6},metadata(Transfer::Pq)).is_err());
    unsafe{blood_thread_leave()};
 }

}
