//! Present a single retained decoded frame. Window layout is expressed in
//! physical pixels to keep framing, captions and snapshots consistent at high DPI.
use crate::{engine::Player, input, settings, video::Rect, with_player};
use gpui::{prelude::*, *};
use std::sync::Arc;

#[derive(Default)]
pub struct Surface {
    image: Option<Arc<RenderImage>>,
    key: Option<Key>,
    layout: Option<Rect>,
}

#[derive(PartialEq, Eq, Clone, Copy)]
struct Key {
    revision: u64,
    width: u32,
    height: u32,
    scaler: i32,
    keep_aspect: i32,
}

impl Key {
    fn read(w: &Window) -> Self {
        let viewport = w.viewport_size();
        let pixels = |v| (f32::from(v) * w.scale_factor()).round().max(1.) as u32;
        Self {
            revision: with_player(|p| p.revision),
            width: pixels(viewport.width),
            height: pixels(viewport.height),
            scaler: settings::output_value("video_scaler",0),
            keep_aspect: settings::get("fKeepAspectRatio",1),
        }
    }
}

impl Surface {
    pub fn changed(&self, w:&Window) -> bool {
        self.key != Some(Key::read(w))
    }

    pub fn clear(&mut self, w:&mut Window) {
        if let Some(old) = self.image.take() {
            let _ = w.drop_image(old);
            input::set_thumbnail_frame(None);
        }
        self.key = None;
        self.layout = None;
    }

    fn update(&mut self, w:&mut Window, key:Key) {
        let next = with_player(|p| render(p,key));
        self.key = Some(key);
        match next {
            Ok(Some((layout,pixels))) => {
                input::set_thumbnail_frame(Some((pixels.width(),pixels.height(),pixels.as_raw())));
                let frame = image::Frame::new(pixels);
                let image = Arc::new(RenderImage::new(vec![frame]));
                if let Some(old) = self.image.replace(image) { let _ = w.drop_image(old); }
                self.layout = Some(layout);
            }
            Ok(None) => {
                self.clear(w);
                self.key = Some(key);
            }
            Err(message) => crate::set_error(&message),
        }
    }

    pub fn view(&mut self, w:&mut Window) -> Div {
        let key = Key::read(w);
        if self.key != Some(key) { self.update(w,key); }
        let background = div().absolute().inset_0().overflow_hidden().bg(rgb(0));
        let (Some(layout),Some(image)) = (self.layout,self.image.as_ref()) else { return background; };
        let scale = w.scale_factor();
        background.child(img(image.clone()).absolute()
            .left(px(layout.x as f32 / scale)).top(px(layout.y as f32 / scale))
            .w(px(layout.width as f32 / scale)).h(px(layout.height as f32 / scale))
            .object_fit(ObjectFit::Fill))
    }
}

fn render(p:&mut Player,key:Key) -> Result<Option<(Rect,image::RgbaImage)>,String> {
    let Some(frame) = p.presented.as_ref() else { return Ok(None) };
    let area = crate::framing::layout(p,frame.width,frame.height,key.width,key.height);
    if area.width == 0 || area.height == 0 { return Ok(None); }
    let menu = crate::disc::in_menu();
    let timestamp = frame.timestamp;
    if menu {
        // The pointer ABI receives physical client coordinates. Rebind PCI
        // even for a still, which might have no next frame after a resize.
        let viewport = crate::disc::menu::Geometry {
            hwnd: crate::host::mpc_frame_hwnd() as usize,
            left: area.x, top: area.y, width: area.width as i32, height: area.height as i32,
            source_width: frame.width as i32, source_height: frame.height as i32,
            rotation: p.video.rotation, flip_x: p.video.flip_x, flip_y: p.video.flip_y,
        };
        if crate::disc::menu::set_geometry(viewport) {
            crate::disc::present_menu(p, timestamp);
        }
    }
    let Some(frame) = p.presented.as_ref() else { return Ok(None) };
    let v = &p.video;
    // A DVD button belongs to the original picture. Compose the mask in
    // source space so that it rotates and flips together with the menu.
    let converted = if menu { None } else { frame.raw.as_ref().filter(|raw|!raw.materialized).and_then(crate::video::render_raw_hdr) };
    let mut source = match converted {
        Some(pixels) => std::borrow::Cow::Owned(pixels),
        None => std::borrow::Cow::Borrowed(frame.bgra.as_slice()),
    };
    if menu {
        crate::disc::menu::overlay(timestamp, frame.width, frame.height, source.to_mut());
    }
    let (width,height,bgra) = if v.rotation == 0 && !v.flip_x && !v.flip_y
        && v.brightness == 0. && v.hue == 0. && v.contrast == 1. && v.saturation == 1. {
        (frame.width,frame.height,source.into_owned())
    } else {
        v.transform(frame.width,frame.height,&source)?
    };
    let (width,height,mut bgra) = crate::shaders::process_view(width,height,bgra,area.width,area.height)?;
    if !menu {
        p.subtitles.overlay(p.transport.state().position,width,height,&mut bgra)?;
    }
    if p.stats { crate::framing::overlay_stats(p,width,height,&mut bgra)?; }
    // GPUI's RenderImage consumes BGRA bytes, even though its image container
    // is named RgbaImage. Do not swap the channels a second time.
    let pixels = image::RgbaImage::from_raw(width,height,bgra).ok_or("Invalid rendered video frame")?;
    Ok(Some((area,pixels)))
}

#[cfg(test)] mod raw_surface_tests {
    use super::{Key,render};
    use crate::engine::Player;
    #[test]
    #[ignore = "requires supplied PQ fixture and a D3D11 adapter"]
    fn headless_pq_pipeline_renderer_shutdown_process() {
        const CHILD:&str="REDUX_RENDERER_EXIT_CHILD";
        if std::env::var_os(CHILD).is_none() {
            let home=tempfile::tempdir().unwrap();
            let override_path=std::env::var_os("REDUX_PQ_EXIT_FIXTURE");
            let generated=if override_path.is_none() {Some(crate::fixtures::Media::new("renderer-close-pq.mkv",&[
                "-f","lavfi","-i","testsrc2=size=384x216:rate=5:duration=3,format=yuv420p10le",
                "-c:v","libx265","-preset","ultrafast","-x265-params","log-level=error:pools=none:frame-threads=1:keyint=1:chromaloc=0:colorprim=9:transfer=16:colormatrix=9:range=limited:max-cll=1000,400",
                "-color_primaries","bt2020","-color_trc","smpte2084","-colorspace","bt2020nc","-color_range","tv","-chroma_sample_location","left"
            ]))} else {None};
            let fixture=override_path.map(std::path::PathBuf::from).unwrap_or_else(||generated.as_ref().unwrap().0.clone());
            let result=std::process::Command::new(std::env::current_exe().unwrap())
                .args(["--exact","surface::raw_surface_tests::headless_pq_pipeline_renderer_shutdown_process","--ignored","--nocapture"])
                .env(CHILD,"1").env("REDUX_PQ_EXIT_FIXTURE",fixture).env("MPC_REDUX_CONFIG_DIR",home.path()).env("BLOOD_SETTINGS_TEST",home.path()).env("BLOOD_DEVICES_TEST",home.path()).output().unwrap();
            assert!(result.status.success(),"exit {:?}\nstdout {}\nstderr {}",result.status.code(),String::from_utf8_lossy(&result.stdout),String::from_utf8_lossy(&result.stderr));
            return;
        }
        crate::initialize().unwrap();
        let source=std::env::var("REDUX_PQ_EXIT_FIXTURE").unwrap();
        let path=crate::wide(&source);
        assert_eq!(unsafe{crate::playlist::mpc_open(path.as_ptr())},1);
        let deadline=std::time::Instant::now()+std::time::Duration::from_secs(20);
        loop {
            crate::host::service();
            let got=crate::with_player(|p|{
                if p.presented.as_ref().is_none_or(|f|f.raw.is_none()) {return false}
                let key=Key{revision:p.revision,width:384,height:216,scaler:0,keep_aspect:1};
                let (_,frame)=render(p,key).unwrap().unwrap();
                assert!(frame.as_raw().chunks_exact(4).any(|px|px[2]>100));true
            });
            if got {break}
            assert!(std::time::Instant::now()<deadline,"no presented raw frame");
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        let end=std::time::Instant::now()+std::time::Duration::from_millis(1800);
        let mut draws=0;
        while std::time::Instant::now()<end {
            crate::host::service();
            crate::with_player(|p|{if p.presented.is_some() {let key=Key{revision:p.revision,width:384,height:216,scaler:0,keep_aspect:1};assert!(render(p,key).unwrap().is_some());draws+=1;}});
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        assert!(draws>2);
        // Pipeline conversion owns a worker-thread cache; also populate the
        // main-thread cache so shutdown covers both D3D owners.
        let local=crate::video::raw_renderer_tests::frame();
        assert!(crate::video::render_raw_hdr(&local).is_some());
        assert!(crate::video::renderer_active());
        let shader="Texture2D t:register(t0); SamplerState s:register(s0); float4 main(float4 p:SV_POSITION,float2 uv:TEXCOORD):SV_Target {return t.Sample(s,uv);}";
        let mut px=[5u8,6,7,255];
        crate::shaders::shader_gpu::process(1,1,&mut px,&[shader.into()]).unwrap();
        assert!(crate::shaders::shader_gpu::active());
        crate::shutdown();
        assert!(!crate::video::renderer_active());assert!(!crate::shaders::shader_gpu::active());
    }
    #[test]
    #[ignore = "requires pinned FFmpeg HEVC encoder and D3D11"]
    fn diagnostic_motion_queue_and_presentation() {
        let override_path=std::env::var_os("REDUX_MOTION_FIXTURE");
        let generated=if override_path.is_none() {Some(crate::fixtures::Media::new("renderer-motion-pq.mp4",&[
            "-f","lavfi","-i","testsrc2=size=1920x1080:rate=24:duration=7,format=yuv420p10le",
            "-c:v","libx265","-preset","ultrafast","-x265-params","log-level=error:pools=none:frame-threads=1:keyint=24:chromaloc=0:colorprim=9:transfer=16:colormatrix=9:range=limited:max-cll=1000,400",
            "-color_primaries","bt2020","-color_trc","smpte2084","-colorspace","bt2020nc","-color_range","tv","-chroma_sample_location","left"
        ]))} else {None};
        let path=override_path.map(std::path::PathBuf::from).unwrap_or_else(||generated.as_ref().unwrap().0.clone());
        crate::initialize().unwrap();
        let path=crate::wide(path.to_str().unwrap());assert_eq!(unsafe{crate::playlist::mpc_open(path.as_ptr())},1);
        let until=std::time::Instant::now()+std::time::Duration::from_secs(5);
        let mut samples=Vec::new();let mut last=0u64;let mut next=std::time::Instant::now();
        while std::time::Instant::now()<until {
            crate::host::service();
            crate::with_player(|p| {
                if p.presented.is_some() && p.revision!=last {
                    let key=Key{revision:p.revision,width:1280,height:720,scaler:0,keep_aspect:1};
                    render(p,key).unwrap();last=p.revision;
                }
                if std::time::Instant::now()>=next {
                    samples.push((p.transport.state().position,p.presented.as_ref().map(|f|f.timestamp),p.rendered,p.dropped));
                    next=std::time::Instant::now()+std::time::Duration::from_secs(1);
                }
            });
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        eprintln!("MOTION_QUEUE_SAMPLES={samples:?}");
        let last=crate::with_player(|p|(p.rendered,p.dropped,p.transport.state().position));
        crate::shutdown();assert!(last.0>=36,"insufficient HDR motion progress: {last:?}");
    }
    #[test] fn progressive_hdr_planes_reach_presented_pixels_and_fallback() {
        let _blood=crate::BloodThread::enter().unwrap();
        let mut p=Player::default();
        crate::video::raw_renderer_tests::force_warp();
        let raw=crate::video::raw_renderer_tests::frame();
        p.presented=Some(crate::engine::Picture{width:2,height:2,bgra:vec![7,7,7,255,7,7,7,255,7,7,7,255,7,7,7,255],raw:Some(raw),timestamp:0});
        let key=Key{revision:0,width:2,height:2,scaler:0,keep_aspect:1};
        let (_,image)=render(&mut p,key).unwrap().unwrap();
        assert_eq!(image.as_raw(),&[0,0,0,255,255,255,255,255,0,0,0,255,255,255,255,255]);
        p.presented.as_mut().unwrap().raw.as_mut().unwrap().interlaced=true;
        let (_,image)=render(&mut p,key).unwrap().unwrap();
        assert_eq!(image.as_raw(),&[7,7,7,255,7,7,7,255,7,7,7,255,7,7,7,255]);
        let raw=p.presented.as_mut().unwrap().raw.as_mut().unwrap();raw.interlaced=false;raw.materialized=true;
        let (_,image)=render(&mut p,key).unwrap().unwrap();
        assert_eq!(image.as_raw(),&[7,7,7,255,7,7,7,255,7,7,7,255,7,7,7,255]);
    }
}
