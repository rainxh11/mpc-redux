unsafe extern "C" {
    fn redux_video_layout(w:u32,h:u32,vw:u32,vh:u32,par:f64,rotation:u32,fill:u32,zx:f64,zy:f64,px:f64,py:f64,out:*mut i32,out_len:usize)->u32;
    fn redux_video_render(src:*const u8,src_len:usize,dst:*mut u8,dst_len:usize,w:u32,h:u32,cx:u32,cy:u32,cw:u32,ch:u32,rotation:u32,fx:u32,fy:u32,brightness:f32,contrast:f32,saturation:f32,hue:f32)->u32;
    fn redux_video_stats(src:*const u8,len:usize,out:*mut u64,out_len:usize)->u32;
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rect { pub x:i32, pub y:i32, pub width:u32, pub height:u32 }
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Crop { pub x:u32, pub y:u32, pub width:u32, pub height:u32 }
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Stats { pub pixels:u64, pub blue_sum:u64, pub green_sum:u64, pub red_sum:u64, pub min_luma:u8, pub max_luma:u8 }
#[derive(Debug, Clone)]
pub struct Video {
    pub rotation:u32, pub flip_x:bool, pub flip_y:bool,
    /// Brightness offset in normalized RGB, contrast and saturation multipliers, hue in radians.
    pub brightness:f32, pub contrast:f32, pub saturation:f32, pub hue:f32,
    pub zoom_x:f64, pub zoom_y:f64, pub position_x:f64, pub position_y:f64,
}
impl Default for Video { fn default()->Self { Self { rotation:0, flip_x:false, flip_y:false, brightness:0.0, contrast:1.0, saturation:1.0, hue:0.0, zoom_x:1.0, zoom_y:1.0, position_x:0.5, position_y:0.5 } } }
impl Video {
    /// Aspect-preserving fit, centered and adjusted by zoom and pan.
    pub fn fit(&self,w:u32,h:u32,vw:u32,vh:u32,par:f64)->Result<Rect,String> { self.layout(w,h,vw,vh,par,false) }
    /// `fill` selects outside fit; false selects inside fit.
    pub fn layout(&self,w:u32,h:u32,vw:u32,vh:u32,par:f64,fill:bool)->Result<Rect,String> {
        if [w,h,vw,vh].iter().any(|x| *x == 0 || *x > 1_000_000) || !matches!(self.rotation,0|90|180|270) || !par.is_finite() || !(0.01..=100.0).contains(&par) || !self.zoom_x.is_finite() || !self.zoom_y.is_finite() || !(0.2..=5.0).contains(&self.zoom_x) || !(0.2..=5.0).contains(&self.zoom_y) || !self.position_x.is_finite() || !self.position_y.is_finite() || !(-10.0..=10.0).contains(&self.position_x) || !(-10.0..=10.0).contains(&self.position_y) { return Err("invalid dimensions or layout settings".into()); }
        // Bound the intermediate result before conversion to a 32-bit native RECT.
        let aspect = w as f64 * par / h as f64;
        if !(0.0001..=10000.0).contains(&aspect) || (vw.max(vh) as f64) * aspect.max(1.0 / aspect) * self.zoom_x.max(self.zoom_y) > 1_000_000_000.0 { return Err("aspect ratio is too extreme".into()); }
        let mut out=[0i32;4];
        let ok=unsafe { redux_video_layout(w,h,vw,vh,par,self.rotation,fill.into(),self.zoom_x,self.zoom_y,self.position_x,self.position_y,out.as_mut_ptr(),out.len()) };
        if ok != 1 || out[2] < 0 || out[3] < 0 { return Err("Blood layout failed".into()); }
        Ok(Rect { x:out[0], y:out[1], width:out[2] as u32, height:out[3] as u32 })
    }
    pub fn transform(&self,w:u32,h:u32,bgra:&[u8])->Result<(u32,u32,Vec<u8>),String> { self.transform_crop(w,h,bgra,Crop{x:0,y:0,width:w,height:h}) }
    /// Crop, rotate, flip and apply color controls to tightly packed BGRA.
    pub fn transform_crop(&self,w:u32,h:u32,bgra:&[u8],crop:Crop)->Result<(u32,u32,Vec<u8>),String> {
        if w==0 || h==0 || !matches!(self.rotation,0|90|180|270) || crop.width==0 || crop.height==0 || crop.x.checked_add(crop.width).is_none_or(|v|v>w) || crop.y.checked_add(crop.height).is_none_or(|v|v>h) { return Err("invalid frame, crop or rotation".into()); }
        if !self.brightness.is_finite() || !self.contrast.is_finite() || !self.saturation.is_finite() || !self.hue.is_finite() || !(-1.0..=1.0).contains(&self.brightness) || !(0.0..=4.0).contains(&self.contrast) || !(0.0..=4.0).contains(&self.saturation) || !(-100.0..=100.0).contains(&self.hue) { return Err("invalid color settings".into()); }
        let len=(w as usize).checked_mul(h as usize).and_then(|v|v.checked_mul(4)).ok_or("frame too large")?;
        if bgra.len()!=len { return Err("BGRA buffer has incorrect length".into()); }
        let out_len=(crop.width as usize).checked_mul(crop.height as usize).and_then(|v|v.checked_mul(4)).ok_or("crop too large")?;
        let mut out=vec![0;out_len];
        let ok=unsafe { redux_video_render(bgra.as_ptr(),bgra.len(),out.as_mut_ptr(),out.len(),w,h,crop.x,crop.y,crop.width,crop.height,self.rotation,self.flip_x.into(),self.flip_y.into(),self.brightness,self.contrast,self.saturation,self.hue) };
        if ok!=1 { return Err("Blood video transform failed".into()); }
        let (ow,oh)=if self.rotation==90||self.rotation==270 {(crop.height,crop.width)}else{(crop.width,crop.height)};
        Ok((ow,oh,out))
    }
    pub fn stats(&self,bgra:&[u8])->Result<Stats,String> {
        if bgra.len()%4!=0 { return Err("BGRA buffer has incorrect length".into()); }
        let mut out=[0u64;6];
        if unsafe { redux_video_stats(bgra.as_ptr(),bgra.len(),out.as_mut_ptr(),out.len()) } != 1 { return Err("Blood video statistics failed".into()); }
        Ok(Stats{pixels:out[0],blue_sum:out[1],green_sum:out[2],red_sum:out[3],min_luma:out[4] as u8,max_luma:out[5] as u8})
    }
}


unsafe extern "C" {
    fn redux_video_deinterlace(bgra:*mut u8,len:usize,w:u32,h:u32,top_first:u32,mode:i32)->u32;
    fn redux_video_deinterlace_blend(src:*const u8,src_len:usize,dst:*mut u8,dst_len:usize,w:u32,h:u32)->u32;
}
/// Deinterlace a tightly packed BGRA frame already known to be interlaced.
/// Modes match MPC-BE: 0 adaptive spatial, 1 weave, 2 blend, 3 bob first
/// field. Mode 4 produces bob's second field, for a caller that emits two
/// output frames with the correct field timestamps. Alpha is preserved.
pub fn deinterlace(bgra:&mut [u8],w:u32,h:u32,top_first:bool,mode:i32)->Result<(),String> {
    if w==0 || h==0 || w>1_000_000 || h>1_000_000 || !(0..=4).contains(&mode) {return Err("invalid deinterlace dimensions or mode".into())}
    let len=(w as usize).checked_mul(h as usize).and_then(|n|n.checked_mul(4)).ok_or("frame too large")?;
    if bgra.len()!=len {return Err("BGRA buffer has incorrect length".into())}
    if mode==1 {return Ok(())}
    let ok=if mode==2 {
        let mut out=Vec::new();
        out.try_reserve_exact(len).map_err(|_|"could not allocate deinterlace frame")?;
        out.resize(len,0);
        let status=unsafe{redux_video_deinterlace_blend(bgra.as_ptr(),len,out.as_mut_ptr(),len,w,h)};
        if status==1 {bgra.copy_from_slice(&out)}
        status
    } else { unsafe{redux_video_deinterlace(bgra.as_mut_ptr(),len,w,h,top_first.into(),mode)} };
    if ok!=1 {return Err("Blood deinterlacing failed".into())}Ok(())
}

#[cfg(test)]
mod deinterlace_tests {
    use super::deinterlace;
    #[test]
    fn field_order_and_bob_second_field() {
        let original=[0,0,0,1,240,240,240,2,0,0,0,3,240,240,240,4];
        let mut top=original;deinterlace(&mut top,1,4,true,0).unwrap();assert_eq!(top,[0,0,0,1,0,0,0,2,0,0,0,3,0,0,0,4]);
        let mut bottom=original;deinterlace(&mut bottom,1,4,false,3).unwrap();assert_eq!(bottom,[240,240,240,1,240,240,240,2,240,240,240,3,240,240,240,4]);
        let mut second=original;deinterlace(&mut second,1,4,true,4).unwrap();assert_eq!(bottom,second);
    }
    #[test]
    fn blend_weave_and_invalid_inputs() {
        let original=[0,0,0,11,200,200,200,22,0,0,0,33];
        let mut blend=original;deinterlace(&mut blend,1,3,true,2).unwrap();assert_eq!(blend,[50,50,50,11,100,100,100,22,50,50,50,33]);
        let mut weave=original;deinterlace(&mut weave,1,3,true,1).unwrap();assert_eq!(weave,original);
        assert!(deinterlace(&mut weave,2,3,true,0).is_err());assert!(deinterlace(&mut weave,1,3,true,5).is_err());
        let mut single=[8,9,10,11];deinterlace(&mut single,1,1,false,0).unwrap();assert_eq!(single,[8,9,10,11]);
    }
}

#[path = "mpcvr_gpu.rs"] mod mpcvr_gpu;
pub(crate) fn shutdown_renderer() { mpcvr_gpu::shutdown(); }
#[cfg(test)] pub(crate) fn renderer_active() -> bool { mpcvr_gpu::active() }
#[cfg(test)] pub(crate) fn renderer_force_failure(value:bool) { mpcvr_gpu::force_failure(value); }
unsafe extern "C" {
    fn redux_mpcvr_pq_plan(transfer:i32,primaries:i32,matrix:i32,range:i32,siting:i32,interlaced:u32,dolby:u32,cll:f64,mastering:f64,target:f64,out:*mut f64,len:usize)->u32;
    fn redux_mpcvr_format(name:*const u8,len:usize,depth:u32)->u32;
    fn redux_mpcvr_pq420(y:*const u8,yn:usize,u:*const u8,un:usize,v:*const u8,vn:usize,dst:*mut u8,dn:usize,w:u32,h:u32,ys:u32,us:u32,vs:u32,layout:u32,siting:u32,range:u32,target:f64,peak:f64)->u32;
}
/// Convert supported progressive PQ/HLG samples using MPCVR's metadata spline.
/// Unsupported or unspecified inputs retain the decoder's compatible BGRA.
pub(crate) fn render_raw_hdr(raw:&crate::decode::RawVideoFrame) -> Option<Vec<u8>> {
    let mastering=match raw.mastering.as_ref().filter(|m|m.has_luminance) {
        Some(m) if m.max_luminance.1>0 && m.max_luminance.0>=0 => f64::from(m.max_luminance.0)/f64::from(m.max_luminance.1),
        Some(_) => return None,
        None => 0.0,
    };
    let cll=raw.content_light.as_ref().map_or(0.0,|c|f64::from(c.max_cll));
    let target=125.0; // MPCVR 0.11.1 default SDR display luminance.
    let mut plan=[0.0;2];
    if unsafe { redux_mpcvr_pq_plan(raw.color_transfer,raw.color_primaries,raw.color_matrix,raw.color_range,raw.chroma_location,raw.interlaced.into(),raw.dolby_vision.into(),cll,mastering,target,plan.as_mut_ptr(),plan.len()) } != 1 {return None}
    let format=unsafe{redux_mpcvr_format(raw.pixel_format.as_ptr(),raw.pixel_format.len(),raw.bit_depth.into())};
    let layout=format.checked_sub(1)?;
    mpcvr_gpu::render(raw,layout,plan[1] as u32,target,plan[0]).ok()
}

#[cfg(test)] pub(crate) mod raw_renderer_tests {
    use super::*;
    use crate::decode::{RawVideoFrame,RawVideoPlane};
    pub(crate) fn force_warp() { mpcvr_gpu::force_warp().unwrap(); }
    pub(crate) fn frame()->RawVideoFrame {
        RawVideoFrame { width:2,height:2,pixel_format:"p010le".into(),bit_depth:10,
            planes:vec![RawVideoPlane{data:vec![0,16,0,235,0,16,0,235],row_bytes:4,height:2},RawVideoPlane{data:vec![0,128,0,128],row_bytes:4,height:1}],
            color_range:1,color_matrix:9,color_transfer:16,color_primaries:9,chroma_location:1,dolby_vision:false,mastering:None,content_light:None,
            timestamp_ms:42,duration_ms:40,timestamp_known:true,interlaced:false,top_field_first:false,hardware_downloaded:false,materialized:false }
    }
    #[test] fn warp_matches_blood_pq_reference_for_colored_chroma() {
        let _blood=crate::BloodThread::enter().unwrap();
        let mut raw=frame();raw.width=4;raw.height=2;raw.pixel_format="yuv420p10le".into();
        raw.planes=vec![RawVideoPlane{data:vec![253,1,253,1,253,1,253,1,253,1,253,1,253,1,253,1],row_bytes:8,height:2},RawVideoPlane{data:vec![0,1,0,3],row_bytes:4,height:1},RawVideoPlane{data:vec![0,2,0,2],row_bytes:4,height:1}];
        let mut reference=vec![0;32];let p=&raw.planes;
        assert_eq!(unsafe{redux_mpcvr_pq420(p[0].data.as_ptr(),p[0].data.len(),p[1].data.as_ptr(),p[1].data.len(),p[2].data.as_ptr(),p[2].data.len(),reference.as_mut_ptr(),reference.len(),4,2,8,4,4,1,1,1,125.0,1000.0)},1);
        let gpu=mpcvr_gpu::render_warp(&raw,1,1,125.0,1000.0).unwrap();
        assert!(gpu.iter().zip(&reference).all(|(a,b)|a.abs_diff(*b)<=2),"gpu={gpu:?} cpu={reference:?}");
    }
    #[test] fn warp_matches_original_mpcvr_24_pq_patches() {
        let _blood=crate::BloodThread::enter().unwrap();
        let cells:[[u16;3];24]=[[64, 512, 512], [150, 512, 512], [260, 512, 512], [380, 512, 512], [470, 512, 512], [550, 512, 512], [635, 512, 512], [725, 512, 512], [390, 480, 560], [390, 550, 480], [390, 460, 470], [390, 590, 560], [425, 390, 682], [450, 450, 600], [450, 560, 540], [450, 440, 550], [220, 520, 485], [220, 475, 515], [615, 575, 520], [615, 490, 557], [675, 535, 490], [720, 550, 455], [785, 530, 555], [940, 512, 512]];
        let expected:[[u8;3];24]=[[0, 0, 0], [17, 17, 17], [50, 50, 50], [110, 110, 110], [160, 160, 160], [199, 199, 199], [233, 233, 233], [255, 255, 255], [193, 88, 74], [35, 124, 169], [0, 141, 47], [175, 73, 230], [255, 98, 31], [255, 99, 65], [193, 119, 227], [215, 129, 49], [0, 42, 41], [38, 37, 12], [211, 210, 255], [255, 190, 184], [200, 236, 255], [212, 244, 255], [255, 239, 246], [255, 255, 255]];
        let mut y=Vec::new();let mut u=Vec::new();let mut v=Vec::new();
        for _ in 0..2 {for c in cells {for _ in 0..2 {y.extend_from_slice(&c[0].to_le_bytes());}}}
        for c in cells {u.extend_from_slice(&c[1].to_le_bytes());v.extend_from_slice(&c[2].to_le_bytes());}
        let mut raw=frame();raw.width=48;raw.height=2;raw.pixel_format="yuv420p10le".into();
        raw.planes=vec![RawVideoPlane{data:y,row_bytes:96,height:2},RawVideoPlane{data:u,row_bytes:48,height:1},RawVideoPlane{data:v,row_bytes:48,height:1}];
        let pixels=mpcvr_gpu::render_warp(&raw,1,1,125.0,1000.0).unwrap();
        for (i,rgb) in expected.iter().enumerate() {let p=&pixels[i*8..i*8+4];let got=[p[2],p[1],p[0]];assert!(got.iter().zip(rgb).all(|(a,b)|a.abs_diff(*b)<=3),"patch {i}: {got:?} expected {rgb:?}");}
    }
    #[test] fn warp_matches_original_mpcvr_24_hlg_patches() {
        let _blood=crate::BloodThread::enter().unwrap();
        let cells:[[u16;3];24]=[[64, 512, 512], [150, 512, 512], [260, 512, 512], [380, 512, 512], [470, 512, 512], [550, 512, 512], [635, 512, 512], [725, 512, 512], [390, 480, 560], [390, 550, 480], [390, 460, 470], [390, 590, 560], [425, 390, 682], [450, 450, 600], [450, 560, 540], [450, 440, 550], [220, 520, 485], [220, 475, 515], [615, 575, 520], [615, 490, 557], [675, 535, 490], [720, 550, 455], [785, 530, 555], [940, 512, 512]];
        let expected:[[u8;3];24]=[[0, 0, 0], [29, 29, 29], [70, 70, 70], [114, 114, 114], [141, 141, 141], [162, 162, 162], [185, 185, 185], [210, 210, 210], [154, 106, 96], [86, 123, 141], [76, 131, 81], [152, 99, 165], [248, 75, 30], [200, 113, 94], [156, 125, 165], [164, 130, 87], [23, 61, 60], [58, 56, 28], [182, 170, 237], [227, 165, 162], [168, 202, 218], [126, 223, 245], [255, 203, 228], [255, 255, 255]];
        let mut y=Vec::new();let mut u=Vec::new();let mut v=Vec::new();
        for _ in 0..2 {for c in cells {for _ in 0..2 {y.extend_from_slice(&c[0].to_le_bytes());}}}
        for c in cells {u.extend_from_slice(&c[1].to_le_bytes());v.extend_from_slice(&c[2].to_le_bytes());}
        let mut raw=frame();raw.width=48;raw.height=2;raw.color_transfer=18;raw.pixel_format="yuv420p10le".into();
        raw.planes=vec![RawVideoPlane{data:y,row_bytes:96,height:2},RawVideoPlane{data:u,row_bytes:48,height:1},RawVideoPlane{data:v,row_bytes:48,height:1}];
        let pixels=mpcvr_gpu::render_warp(&raw,1,1,125.0,1000.0).unwrap();
        for (i,rgb) in expected.iter().enumerate() {let p=&pixels[i*8..i*8+4];let got=[p[2],p[1],p[0]];assert!(got.iter().zip(rgb).all(|(a,b)|a.abs_diff(*b)<=3),"patch {i}: {got:?} expected {rgb:?}");}
    }
    #[test] fn hlg_reported_metadata_reaches_presentation_converter() {
        let _blood=crate::BloodThread::enter().unwrap();mpcvr_gpu::force_warp().unwrap();
        let mut raw=frame();raw.color_transfer=18;
        let pixels=render_raw_hdr(&raw).unwrap();
        assert_eq!(pixels,[0,0,0,255,255,255,255,255,0,0,0,255,255,255,255,255]);
        raw.chroma_location=0;assert!(render_raw_hdr(&raw).is_none());
    }
    #[test]
    #[ignore = "requires pinned FFmpeg HEVC encoder and a D3D11 adapter"]
    fn real_4k_top_left_pq_source_matches_blood_crop() {
        let _blood=crate::BloodThread::enter().unwrap();
        let override_path=std::env::var_os("REDUX_RENDERER_SAMPLE");
        let generated=if override_path.is_none() {Some(crate::fixtures::Media::new("renderer-generated-4k.mkv",&[
            "-f","lavfi","-i","testsrc2=size=3840x2160:rate=1:duration=1,format=yuv420p10le",
            "-c:v","libx265","-preset","ultrafast","-x265-params","log-level=error:pools=none:frame-threads=1:keyint=1:chromaloc=2:colorprim=9:transfer=16:colormatrix=9:range=limited:max-cll=1051,400",
            "-color_primaries","bt2020","-color_trc","smpte2084","-colorspace","bt2020nc","-color_range","tv","-chroma_sample_location","topleft"
        ]))} else {None};
        let path=override_path.map(std::path::PathBuf::from).unwrap_or_else(||generated.as_ref().unwrap().0.clone());
        let mut decoder=crate::decode::Decoder::open_media(path.to_str().unwrap(),&crate::decode::Cancel::default(),false).unwrap();
        decoder.set_raw_video_enabled(true);
        let _frame=loop {match decoder.next_frame().unwrap() {Some(crate::decode::Frame::Video{..})=>break (),Some(_)=>{},None=>panic!("no video")}};
        let raw=decoder.take_raw_video_frame().expect("raw video");
        assert_eq!((raw.width,raw.height,raw.bit_depth,raw.chroma_location),(3840,2160,10,3));
        assert_eq!(raw.pixel_format,"yuv420p10le");assert_eq!(raw.color_transfer,16);assert!(!raw.dolby_vision);
        let cll=raw.content_light.as_ref().map_or(0,|c|c.max_cll);assert_eq!(cll,1051);
        let start=std::time::Instant::now();let gpu=render_raw_hdr(&raw).expect("HDR conversion");
        eprintln!("REAL_4K_PQ_FIRST_MS={:.3}",start.elapsed().as_secs_f64()*1000.0);
        let crop=|plane:&RawVideoPlane,row:usize,rows:usize| {let mut data=Vec::new();for y in 0..rows {let start=y*plane.row_bytes as usize;data.extend_from_slice(&plane.data[start..start+row]);}data};
        let y=crop(&raw.planes[0],8,4);let u=crop(&raw.planes[1],4,2);let v=crop(&raw.planes[2],4,2);let mut cpu=vec![0;64];
        assert_eq!(unsafe{redux_mpcvr_pq420(y.as_ptr(),y.len(),u.as_ptr(),u.len(),v.as_ptr(),v.len(),cpu.as_mut_ptr(),cpu.len(),4,4,8,4,4,1,3,1,125.0,1051.0)},1);
        for row in 0..3 {for col in 0..3 {for c in 0..4 {let a=gpu[(row*3840+col)*4+c];let b=cpu[(row*4+col)*4+c];assert!(a.abs_diff(b)<=2,"pixel {col},{row}: {a} vs {b}");}}}
    }
    #[test] fn cached_gpu_resources_follow_transfer_changes() {
        let _blood=crate::BloodThread::enter().unwrap();mpcvr_gpu::force_warp().unwrap();
        let mut raw=frame();raw.planes[0].data=[0,128,0,128,0,128,0,128].to_vec();
        let pq=render_raw_hdr(&raw).unwrap();raw.color_transfer=18;
        let hlg=render_raw_hdr(&raw).unwrap();assert_ne!(pq,hlg);
        raw.color_transfer=16;assert_eq!(render_raw_hdr(&raw).unwrap(),pq);
        shutdown_renderer();
    }
    #[test] fn pq_software_conversion_measures_a_synthetic_frame() {
        let _blood=crate::BloodThread::enter().unwrap();
        let mut raw=frame();mpcvr_gpu::force_warp().unwrap();raw.width=192;raw.height=108;
        raw.planes[0]=RawVideoPlane{data:vec![0,128].into_iter().cycle().take(192*108*2).collect(),row_bytes:384,height:108};
        raw.planes[1]=RawVideoPlane{data:vec![0,128,0,128].into_iter().cycle().take(192*54*2).collect(),row_bytes:384,height:54};
        let start=std::time::Instant::now();let pixels=render_raw_hdr(&raw).unwrap();
        eprintln!("PQ_192x108_MS={:.3}",start.elapsed().as_secs_f64()*1000.0);
        assert_eq!(pixels.len(),192*108*4);assert!(pixels.chunks_exact(4).all(|p|p[3]==255));
    }
    #[test] fn pq_1080p_software_measurement() {
        let _blood=crate::BloodThread::enter().unwrap();
        let mut raw=frame();raw.width=1920;raw.height=1080;
        raw.planes[0]=RawVideoPlane{data:vec![0,128].into_iter().cycle().take(1920*1080*2).collect(),row_bytes:3840,height:1080};
        raw.planes[1]=RawVideoPlane{data:vec![0,128,0,128].into_iter().cycle().take(1920*540*2).collect(),row_bytes:3840,height:540};
        let warm=render_raw_hdr(&raw).unwrap();assert_eq!(warm.len(),1920*1080*4);
        let start=std::time::Instant::now();let pixels=render_raw_hdr(&raw).unwrap();
        eprintln!("PQ_1920x1080_WARM_MS={:.3}",start.elapsed().as_secs_f64()*1000.0);
        assert_eq!(pixels.len(),1920*1080*4);assert_eq!(pixels[3],255);
    }
    #[test] fn progressive_hdr_uses_raw_planes_and_invalid_metadata_falls_back() {
        let _blood=crate::BloodThread::enter().unwrap();
        let mut raw=frame();
        mpcvr_gpu::force_warp().unwrap();
        let out=render_raw_hdr(&raw).unwrap();
        assert_eq!(out,[0,0,0,255,255,255,255,255,0,0,0,255,255,255,255,255]);
        raw.dolby_vision=true;assert!(render_raw_hdr(&raw).is_none());raw.dolby_vision=false;
        raw.interlaced=true;assert!(render_raw_hdr(&raw).is_none());raw.interlaced=false;
        raw.color_range=0;assert!(render_raw_hdr(&raw).is_none());raw.color_range=1;
        raw.chroma_location=0;assert!(render_raw_hdr(&raw).is_none());raw.chroma_location=1;
        raw.planes[0].data.truncate(2);assert!(render_raw_hdr(&raw).is_none());
    }
}
