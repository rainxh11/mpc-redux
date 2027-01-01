//! Windowless D3D11 shader compilation and rendering for explicitly selected HLSL.
use windows::{core::{s, PCSTR}, Win32::{Foundation::HMODULE, Graphics::{Direct3D::{*, Fxc::*}, Direct3D11::*, Dxgi::Common::*}}};
use std::{cell::RefCell, collections::HashMap, time::Instant};
unsafe extern "C" {
    fn redux_shaders_resource_plan(same:u32,exists:u32,old_w:u32,old_h:u32,w:u32,h:u32,bytes:u64,passes:u64)->u32;
    fn redux_shaders_cache_action(found:u32,entries:u64)->u32;
    fn redux_shaders_pass_route(index:u64,count:u64,out:*mut u32,out_len:usize)->u32;
}

const VS:&str = "struct V { float4 p:SV_POSITION; float2 uv:TEXCOORD; }; V main(uint id:SV_VertexID) { V o; float2 p=float2((id << 1) & 2,id & 2); o.uv=p; o.p=float4(p.x*2-1,1-p.y*2,0,1); return o; }";
fn err(e:windows::core::Error)->String { format!("D3D11: {e}") }
fn blob_bytes(blob:&ID3DBlob)->&[u8] { unsafe {std::slice::from_raw_parts(blob.GetBufferPointer().cast(),blob.GetBufferSize())} }
pub fn compile(source:&str, target:&str)->Result<ID3DBlob,String> {
    if source.len()>4*1024*1024 || source.contains('\0') {return Err("Invalid shader source size or null character.".into())}
    let target=std::ffi::CString::new(target).map_err(|e|e.to_string())?;
    let mut code=None; let mut diagnostics=None;
    let result=unsafe {D3DCompile(source.as_ptr().cast(),source.len(),PCSTR::null(),None,None,s!("main"),PCSTR(target.as_ptr().cast()),0,0,&mut code,Some(&mut diagnostics))};
    if let Err(e)=result {let detail=diagnostics.as_ref().map(|b|String::from_utf8_lossy(blob_bytes(b)).trim_end_matches('\0').to_owned()).unwrap_or_default();return Err(format!("Shader compilation failed: {detail} ({e})"))}
    code.ok_or_else(||"Shader compiler returned no bytecode.".into())
}
pub fn validate(source:&str)->Result<(),String> {compile(source,"ps_4_0").map(|_|())}
struct Targets { width:u32,height:u32, textures:[ID3D11Texture2D;2], srvs:[ID3D11ShaderResourceView;2], rtvs:[ID3D11RenderTargetView;2], staging:ID3D11Texture2D, constants:ID3D11Buffer }
struct Gpu { device:ID3D11Device, context:ID3D11DeviceContext, vertex:ID3D11VertexShader, sampler:ID3D11SamplerState, start:Instant, counter:u32, cached_sources:Vec<String>, shaders:Vec<ID3D11PixelShader>, shader_cache:HashMap<String,ID3D11PixelShader>, targets:Option<Targets> }
impl Gpu {
 fn new()->Result<Self,String> { Self::create(false) }
 fn create(warp_only:bool)->Result<Self,String> { unsafe {
    let mut device=None;let mut context=None;
    let driver=if warp_only {D3D_DRIVER_TYPE_WARP} else {D3D_DRIVER_TYPE_HARDWARE};
    let mut result=D3D11CreateDevice(None,driver,HMODULE::default(),D3D11_CREATE_DEVICE_BGRA_SUPPORT,None,D3D11_SDK_VERSION,Some(&mut device),None,Some(&mut context));
    if result.is_err() { result=D3D11CreateDevice(None,D3D_DRIVER_TYPE_WARP,HMODULE::default(),D3D11_CREATE_DEVICE_BGRA_SUPPORT,None,D3D11_SDK_VERSION,Some(&mut device),None,Some(&mut context)); }
    result.map_err(err)?;let device=device.ok_or("No D3D device")?;let context=context.ok_or("No D3D context")?;
    let bytecode=compile(VS,"vs_4_0")?; let mut vertex=None;device.CreateVertexShader(blob_bytes(&bytecode),None,Some(&mut vertex)).map_err(err)?;
    let desc=D3D11_SAMPLER_DESC{Filter:D3D11_FILTER_MIN_MAG_MIP_LINEAR,AddressU:D3D11_TEXTURE_ADDRESS_CLAMP,AddressV:D3D11_TEXTURE_ADDRESS_CLAMP,AddressW:D3D11_TEXTURE_ADDRESS_CLAMP,MaxLOD:f32::MAX,..Default::default()}; let mut sampler=None;device.CreateSamplerState(&desc,Some(&mut sampler)).map_err(err)?;
    Ok(Self{device,context,vertex:vertex.ok_or("No vertex shader")?,sampler:sampler.ok_or("No sampler")?,start:Instant::now(),counter:0,cached_sources:Vec::new(),shaders:Vec::new(),shader_cache:HashMap::new(),targets:None})
 } }
 fn run(&mut self,width:u32,height:u32,pixels:&mut [u8],sources:&[String])->Result<(),String> { unsafe {
    let (exists,old_w,old_h)=self.targets.as_ref().map_or((0,0,0),|t|(1,t.width,t.height));
    let plan=redux_shaders_resource_plan(u32::from(self.cached_sources == sources),exists,old_w,old_h,width,height,pixels.len() as u64,sources.len() as u64);
    if plan==0 {return Err("Invalid shader frame or pass list.".into())}
    if plan&1 != 0 {
        let mut shaders=Vec::with_capacity(sources.len());
        for src in sources {
            let action=redux_shaders_cache_action(u32::from(self.shader_cache.contains_key(src)),self.shader_cache.len() as u64);
            let shader=if action==1 {self.shader_cache.get(src).ok_or("Missing cached shader")?.clone()} else if action==2 || action==3 {
                let code=compile(src,"ps_4_0")?;let mut ps=None;self.device.CreatePixelShader(blob_bytes(&code),None,Some(&mut ps)).map_err(err)?;
                let shader=ps.ok_or("No pixel shader")?;
                if action==3 {self.shader_cache.clear()}
                self.shader_cache.insert(src.clone(),shader.clone());shader
            } else {return Err("Invalid shader cache state.".into())};shaders.push(shader);
        }
        self.shaders=shaders;self.cached_sources=sources.to_vec();
    }
    if plan&2 != 0 {
        let mut desc=D3D11_TEXTURE2D_DESC{Width:width,Height:height,MipLevels:1,ArraySize:1,Format:DXGI_FORMAT_B8G8R8A8_UNORM,SampleDesc:DXGI_SAMPLE_DESC{Count:1,Quality:0},Usage:D3D11_USAGE_DEFAULT,BindFlags:(D3D11_BIND_SHADER_RESOURCE.0|D3D11_BIND_RENDER_TARGET.0) as u32,..Default::default()};
        let mut textures=Vec::new();let mut srvs=Vec::new();let mut rtvs=Vec::new();
        for _ in 0..2 {let mut tex=None;self.device.CreateTexture2D(&desc,None,Some(&mut tex)).map_err(err)?;let tex=tex.ok_or("No texture")?;
          let mut srv=None;let mut rtv=None;self.device.CreateShaderResourceView(&tex,None,Some(&mut srv)).map_err(err)?;self.device.CreateRenderTargetView(&tex,None,Some(&mut rtv)).map_err(err)?;
          textures.push(tex);srvs.push(srv.ok_or("No shader resource view")?);rtvs.push(rtv.ok_or("No render target view")?);
        }
        desc.Usage=D3D11_USAGE_STAGING;desc.BindFlags=0;desc.CPUAccessFlags=D3D11_CPU_ACCESS_READ.0 as u32;let mut staging=None;self.device.CreateTexture2D(&desc,None,Some(&mut staging)).map_err(err)?;
        let bd=D3D11_BUFFER_DESC{ByteWidth:32,Usage:D3D11_USAGE_DEFAULT,BindFlags:D3D11_BIND_CONSTANT_BUFFER.0 as u32,..Default::default()};let mut constants=None;self.device.CreateBuffer(&bd,None,Some(&mut constants)).map_err(err)?;
        self.targets=Some(Targets{width,height,textures:textures.try_into().map_err(|_|"Texture count")?,srvs:srvs.try_into().map_err(|_|"Shader view count")?,rtvs:rtvs.try_into().map_err(|_|"Target view count")?,staging:staging.ok_or("No staging texture")?,constants:constants.ok_or("No constants")?});
    }
    let targets=self.targets.as_ref().unwrap();
    self.context.UpdateSubresource(&targets.textures[0],0,None,pixels.as_ptr().cast(),width.checked_mul(4).ok_or("Frame too wide")?,0);
    let constants:[u32;8]=[(1.0f32/width as f32).to_bits(),(1.0f32/height as f32).to_bits(),(width as f32).to_bits(),(height as f32).to_bits(),self.counter,self.start.elapsed().as_secs_f32().to_bits(),0,0];
    self.context.UpdateSubresource(&targets.constants,0,None,constants.as_ptr().cast(),0,0);
    self.context.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);self.context.VSSetShader(&self.vertex,None);self.context.RSSetViewports(Some(&[D3D11_VIEWPORT{Width:width as f32,Height:height as f32,MinDepth:0.0,MaxDepth:1.0,..Default::default()}]));self.context.PSSetSamplers(0,Some(&[Some(self.sampler.clone())]));self.context.PSSetConstantBuffers(0,Some(&[Some(targets.constants.clone())]));
    let mut current=0usize;
    for (index,ps) in self.shaders.iter().enumerate() { let mut route=[0u32;2];
      if redux_shaders_pass_route(index as u64,self.shaders.len() as u64,route.as_mut_ptr(),route.len())!=1 || route[0] as usize!=current {return Err("Invalid shader pass route.".into())}
      let next=route[1] as usize;
      self.context.PSSetShader(ps,None);self.context.PSSetShaderResources(0,Some(&[Some(targets.srvs[current].clone())]));self.context.OMSetRenderTargets(Some(&[Some(targets.rtvs[next].clone())]),None);self.context.Draw(3,0);self.context.PSSetShaderResources(0,Some(&[None]));self.context.OMSetRenderTargets(None,None);current=next;
    }
    self.context.CopyResource(&targets.staging,&targets.textures[current]);let mut mapped=D3D11_MAPPED_SUBRESOURCE::default();self.context.Map(&targets.staging,0,D3D11_MAP_READ,0,Some(&mut mapped)).map_err(err)?;let row=width as usize*4;for y in 0..height as usize {std::ptr::copy_nonoverlapping((mapped.pData as *const u8).add(y*mapped.RowPitch as usize),pixels.as_mut_ptr().add(y*row),row)}self.context.Unmap(&targets.staging,0);self.counter=self.counter.wrapping_add(1);Ok(())
 } }
}
#[cfg(test)] pub(super) fn test_warp(width:u32,height:u32,pixels:&mut [u8],sources:&[String])->Result<(),String> { Gpu::create(true)?.run(width,height,pixels,sources) }
thread_local! { static GPU:RefCell<Option<Gpu>>=const {RefCell::new(None)}; }
#[cfg(test)] pub(super) fn force_warp_for_test()->Result<(),String> {let gpu=Gpu::create(true)?;GPU.with_borrow_mut(|slot|*slot=Some(gpu));Ok(())}
#[cfg(test)] thread_local! {static FORCE_FAILURE:std::cell::Cell<bool>=const {std::cell::Cell::new(false)};}
#[cfg(test)] pub(super) fn force_failure_for_test(value:bool) {FORCE_FAILURE.with(|v|v.set(value));}
pub(crate) fn shutdown() { GPU.with_borrow_mut(|gpu| { gpu.take(); }); }
#[cfg(test)] pub(crate) fn active() -> bool { GPU.with_borrow(|gpu|gpu.is_some()) }
pub fn process(width:u32,height:u32,pixels:&mut [u8],sources:&[String])->Result<(),String> { #[cfg(test)] if FORCE_FAILURE.with(|v|v.get()) {return Err("Injected test renderer failure".into())} GPU.with_borrow_mut(|g| {if g.is_none(){*g=Some(Gpu::new()?)} let result=g.as_mut().unwrap().run(width,height,pixels,sources);if result.is_err(){*g=None}result}) }

#[cfg(test)] mod tests { use super::*; #[test] fn offscreen_chain_and_diagnostics() { let _scope=crate::BloodThread::enter().unwrap(); let inv="Texture2D t:register(t0); SamplerState s:register(s0); float4 main(float4 p:SV_POSITION,float2 uv:TEXCOORD):SV_Target {return 1-t.Sample(s,uv);}"; assert!(validate("bad shader").is_err());let mut p=[0,32,255,255, 255,128,16,255];process(2,1,&mut p,&[inv.into()]).unwrap();assert_eq!(p,[255,223,0,0,0,127,239,0]);process(2,1,&mut p,&[inv.into(),inv.into()]).unwrap();assert_eq!(p,[255,223,0,0,0,127,239,0]); } }
#[cfg(test)] mod stock_tests {
    use super::*;
    fn src(bytes:&[u8])->String { bytes.iter().map(|&b|char::from(b)).collect() }
    #[test] fn warp_headless_readback() {
        let _scope=crate::BloodThread::enter().unwrap();
        let mut g=Gpu::create(true).unwrap();
        let source=src(include_bytes!("../../../MPC-BE-1.9.3/distrib/Shaders11/Invert.hlsl"));
        let mut pixels=[1,2,3,255, 40,80,120,255];
        g.run(2,1,&mut pixels,&[source]).unwrap();
        assert_eq!(pixels,[254,253,252,0,215,175,135,0]);
        use windows::core::Interface;
        let target=g.targets.as_ref().unwrap().textures[0].as_raw();
        let invert=src(include_bytes!("../../../MPC-BE-1.9.3/distrib/Shaders11/Invert.hlsl"));
        let gray=src(include_bytes!("../../../MPC-BE-1.9.3/distrib/Shaders11/Grayscale.hlsl"));
        g.run(2,1,&mut pixels,&[gray]).unwrap();g.run(2,1,&mut pixels,&[invert]).unwrap();
        assert_eq!(g.shader_cache.len(),2);assert_eq!(g.targets.as_ref().unwrap().textures[0].as_raw(),target);
        let mut larger=[0u8;12];g.run(3,1,&mut larger,&g.cached_sources.clone()).unwrap();assert_eq!(g.targets.as_ref().unwrap().width,3);
    }
    #[test] fn stock_sharpen_color_and_explicit_user_shader_readback() {
        let _scope=crate::BloodThread::enter().unwrap();
        let sharp=src(include_bytes!("../../../MPC-BE-1.9.3/distrib/Shaders11/Sharpen.hlsl"));
        let gray=src(include_bytes!("../../../MPC-BE-1.9.3/distrib/Shaders11/Grayscale.hlsl"));
        let gamma=src(include_bytes!("../../../MPC-BE-1.9.3/distrib/Shaders11/Gamma.hlsl"));
        for s in [&sharp,&gray,&gamma] {validate(s).unwrap();}
        let mut pixels=vec![40u8; 5*5*4]; for p in pixels.chunks_exact_mut(4) {p[3]=255} pixels[(2*5+2)*4]=150;
        let before=pixels.clone(); process(5,5,&mut pixels,&[sharp,gray]).unwrap(); assert_ne!(before,pixels); for p in pixels.chunks_exact(4) {assert_eq!(p[0],p[1]);assert_eq!(p[1],p[2]);}
        let custom="Texture2D tex:register(t0); SamplerState s:register(s0); float4 main(float4 p:SV_POSITION,float2 uv:TEXCOORD):SV_Target {float4 c=tex.Sample(s,uv);return float4(c.r,0,0,1);}";
        process(5,5,&mut pixels,&[custom.into()]).unwrap(); assert!(pixels.chunks_exact(4).all(|p|p[0]==0 && p[1]==0 && p[3]==255));
        let dx9=src(include_bytes!("../../../MPC-BE-1.9.3/src/Shaders/OnePassResizers/resizer_bilinear.hlsl"));
        assert!(validate(&dx9).is_err());
    }
}
