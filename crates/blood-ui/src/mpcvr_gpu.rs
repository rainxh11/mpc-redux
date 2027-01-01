//! D3D11 resources for the Blood-selected MPCVR HDR conversion pass.
use std::{cell::RefCell, ffi::c_void};
use windows::{Win32::{Foundation::HMODULE, Graphics::{Direct3D::*,Direct3D11::*,Dxgi::Common::*}}};
use crate::decode::RawVideoFrame;
unsafe extern "C" { fn redux_mpcvr_shader(out:*mut u8,len:usize)->u64; }
const VS:&str="struct V {float4 p:SV_POSITION;float2 uv:TEXCOORD;}; V main(uint id:SV_VertexID){V o;float2 p=float2((id<<1)&2,id&2);o.uv=p;o.p=float4(p.x*2-1,1-p.y*2,0,1);return o;}";
fn err(e:windows::core::Error)->String {format!("D3D11: {e}")}
fn source()->Result<String,String> {
    let n=unsafe{redux_mpcvr_shader(std::ptr::null_mut(),0)} as usize;
    if n==0 || n>1024*1024 {return Err("Invalid Blood renderer shader length".into())}
    let mut bytes=vec![0;n];
    if unsafe{redux_mpcvr_shader(bytes.as_mut_ptr(),bytes.len())} as usize!=n {return Err("Renderer shader changed".into())}
    String::from_utf8(bytes).map_err(|e|e.to_string())
}
fn blob(b:&windows::Win32::Graphics::Direct3D::ID3DBlob)->&[u8] {unsafe{std::slice::from_raw_parts(b.GetBufferPointer().cast(),b.GetBufferSize())}}
struct Textures {w:u32,h:u32,planar:bool,y:ID3D11Texture2D,u:ID3D11Texture2D,v:Option<ID3D11Texture2D>,views:[ID3D11ShaderResourceView;3],output:ID3D11Texture2D,rtv:ID3D11RenderTargetView,staging:ID3D11Texture2D,constants:ID3D11Buffer}
struct Gpu {device:ID3D11Device,context:ID3D11DeviceContext,vs:ID3D11VertexShader,ps:ID3D11PixelShader,sampler:ID3D11SamplerState,tex:Option<Textures>}
impl Gpu {
 fn new(warp:bool)->Result<Self,String>{unsafe {
    let mut dev=None;let mut ctx=None;
    let driver=if warp {D3D_DRIVER_TYPE_WARP}else{D3D_DRIVER_TYPE_HARDWARE};
    D3D11CreateDevice(None,driver,HMODULE::default(),D3D11_CREATE_DEVICE_BGRA_SUPPORT,None,D3D11_SDK_VERSION,Some(&mut dev),None,Some(&mut ctx)).map_err(err)?;
    let device=dev.ok_or("Missing D3D device")?;let context=ctx.ok_or("Missing D3D context")?;
    let code=crate::shaders::shader_gpu::compile(VS,"vs_4_0")?;let mut vs=None;device.CreateVertexShader(blob(&code),None,Some(&mut vs)).map_err(err)?;
    let shader=source()?;let code=crate::shaders::shader_gpu::compile(&shader,"ps_4_0")?;let mut ps=None;device.CreatePixelShader(blob(&code),None,Some(&mut ps)).map_err(err)?;
    let desc=D3D11_SAMPLER_DESC{Filter:D3D11_FILTER_MIN_MAG_MIP_LINEAR,AddressU:D3D11_TEXTURE_ADDRESS_CLAMP,AddressV:D3D11_TEXTURE_ADDRESS_CLAMP,AddressW:D3D11_TEXTURE_ADDRESS_CLAMP,MaxLOD:f32::MAX,..Default::default()};let mut sampler=None;device.CreateSamplerState(&desc,Some(&mut sampler)).map_err(err)?;
    Ok(Self{device,context,vs:vs.ok_or("Missing vertex shader")?,ps:ps.ok_or("Missing pixel shader")?,sampler:sampler.ok_or("Missing sampler")?,tex:None})
 }}
 unsafe fn resources(&self,w:u32,h:u32,planar:bool)->Result<Textures,String>{unsafe {
    fn texture(device:&ID3D11Device,w:u32,h:u32,format:DXGI_FORMAT,usage:D3D11_USAGE,bind:u32,cpu:u32)->Result<ID3D11Texture2D,String>{unsafe{
        let d=D3D11_TEXTURE2D_DESC{Width:w,Height:h,MipLevels:1,ArraySize:1,Format:format,SampleDesc:DXGI_SAMPLE_DESC{Count:1,Quality:0},Usage:usage,BindFlags:bind,CPUAccessFlags:cpu,..Default::default()};let mut out=None;device.CreateTexture2D(&d,None,Some(&mut out)).map_err(err)?;out.ok_or("Missing texture".into())
    }}
    fn view(device:&ID3D11Device,t:&ID3D11Texture2D)->Result<ID3D11ShaderResourceView,String>{unsafe{let mut out=None;device.CreateShaderResourceView(t,None,Some(&mut out)).map_err(err)?;out.ok_or("Missing texture view".into())}}
    let y=texture(&self.device,w,h,DXGI_FORMAT_R16_UNORM,D3D11_USAGE_DEFAULT,D3D11_BIND_SHADER_RESOURCE.0 as u32,0)?;
    let u=texture(&self.device,w/2,h/2,if planar{DXGI_FORMAT_R16_UNORM}else{DXGI_FORMAT_R16G16_UNORM},D3D11_USAGE_DEFAULT,D3D11_BIND_SHADER_RESOURCE.0 as u32,0)?;
    let v=if planar{Some(texture(&self.device,w/2,h/2,DXGI_FORMAT_R16_UNORM,D3D11_USAGE_DEFAULT,D3D11_BIND_SHADER_RESOURCE.0 as u32,0)?)}else{None};
    let views=[view(&self.device,&y)?,view(&self.device,&u)?,view(&self.device,v.as_ref().unwrap_or(&u))?];
    let output=texture(&self.device,w,h,DXGI_FORMAT_B8G8R8A8_UNORM,D3D11_USAGE_DEFAULT,D3D11_BIND_RENDER_TARGET.0 as u32,0)?;
    let mut rtv=None;self.device.CreateRenderTargetView(&output,None,Some(&mut rtv)).map_err(err)?;
    let staging=texture(&self.device,w,h,DXGI_FORMAT_B8G8R8A8_UNORM,D3D11_USAGE_STAGING,0,D3D11_CPU_ACCESS_READ.0 as u32)?;
    let desc=D3D11_BUFFER_DESC{ByteWidth:32,Usage:D3D11_USAGE_DEFAULT,BindFlags:D3D11_BIND_CONSTANT_BUFFER.0 as u32,..Default::default()};let mut constants=None;self.device.CreateBuffer(&desc,None,Some(&mut constants)).map_err(err)?;
    Ok(Textures{w,h,planar,y,u,v,views,output,rtv:rtv.ok_or("Missing output view")?,staging,constants:constants.ok_or("Missing constants")?})
 }}
 fn run(&mut self,raw:&RawVideoFrame,layout:u32,range:u32,target:f64,peak:f64)->Result<Vec<u8>,String>{unsafe{
    let w=raw.width;let h=raw.height;let planar=layout%2==1;
    if w==0 || h==0 || w%2!=0 || h%2!=0 || w>8192 || h>8192 || u64::from(w)*u64::from(h)>16_777_216 {return Err("Unsupported frame dimensions".into())}
    let count=if planar {3}else{2};if raw.planes.len()!=count {return Err("Invalid plane count".into())}
    for (i,p) in raw.planes.iter().enumerate() {let (row,rows)=if i==0 {(w*2,h)} else {(if planar {w}else{w*2},h/2)};if p.row_bytes<row || p.height<rows || (p.row_bytes as usize).checked_mul(rows as usize).is_none_or(|n|n>p.data.len()) {return Err("Invalid plane".into())}}
    if self.tex.as_ref().is_none_or(|t|t.w!=w||t.h!=h||t.planar!=planar){self.tex=Some(self.resources(w,h,planar)?)}
    let t=self.tex.as_ref().unwrap();let p=&raw.planes;
    self.context.UpdateSubresource(&t.y,0,None,p[0].data.as_ptr().cast::<c_void>(),p[0].row_bytes,0);
    self.context.UpdateSubresource(&t.u,0,None,p[1].data.as_ptr().cast::<c_void>(),p[1].row_bytes,0);
    if let Some(v)=&t.v {self.context.UpdateSubresource(v,0,None,p[2].data.as_ptr().cast::<c_void>(),p[2].row_bytes,0)}
    let params=[w as f32,h as f32,target as f32,peak as f32,layout as f32,raw.chroma_location as f32,range as f32,raw.color_transfer as f32];
    self.context.UpdateSubresource(&t.constants,0,None,params.as_ptr().cast(),0,0);
    self.context.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);self.context.VSSetShader(&self.vs,None);self.context.PSSetShader(&self.ps,None);
    self.context.RSSetViewports(Some(&[D3D11_VIEWPORT{Width:w as f32,Height:h as f32,MinDepth:0.0,MaxDepth:1.0,..Default::default()}]));
    self.context.PSSetSamplers(0,Some(&[Some(self.sampler.clone())]));self.context.PSSetConstantBuffers(0,Some(&[Some(t.constants.clone())]));
    self.context.PSSetShaderResources(0,Some(&[Some(t.views[0].clone()),Some(t.views[1].clone()),Some(t.views[2].clone())]));
    self.context.OMSetRenderTargets(Some(&[Some(t.rtv.clone())]),None);self.context.Draw(3,0);self.context.PSSetShaderResources(0,Some(&[None,None,None]));self.context.OMSetRenderTargets(None,None);
    self.context.CopyResource(&t.staging,&t.output);let mut map=D3D11_MAPPED_SUBRESOURCE::default();self.context.Map(&t.staging,0,D3D11_MAP_READ,0,Some(&mut map)).map_err(err)?;
    let row=w as usize*4;let mut result=vec![0;row*h as usize];for y in 0..h as usize {std::ptr::copy_nonoverlapping((map.pData as *const u8).add(y*map.RowPitch as usize),result.as_mut_ptr().add(y*row),row)}self.context.Unmap(&t.staging,0);Ok(result)
 }}
}
thread_local! {static GPU:RefCell<Option<Gpu>>=const {RefCell::new(None)};}
#[cfg(test)] thread_local! {static FORCE_FAILURE:std::cell::Cell<bool>=const {std::cell::Cell::new(false)};}
#[cfg(test)] pub(super) fn force_failure(value:bool) { FORCE_FAILURE.with(|flag|flag.set(value)); }
pub(super) fn render(raw:&RawVideoFrame,layout:u32,range:u32,target:f64,peak:f64)->Result<Vec<u8>,String>{#[cfg(test)] if FORCE_FAILURE.with(|flag|flag.get()) {return Err("Injected GPU failure".into())} GPU.with_borrow_mut(|g|{if g.is_none(){*g=Some(Gpu::new(false)?)}let result=g.as_mut().unwrap().run(raw,layout,range,target,peak);if result.is_err(){*g=None}result})}
#[cfg(test)] pub(super) fn render_warp(raw:&RawVideoFrame,layout:u32,range:u32,target:f64,peak:f64)->Result<Vec<u8>,String>{Gpu::new(true)?.run(raw,layout,range,target,peak)}

#[cfg(test)] pub(super) fn force_warp()->Result<(),String> {let gpu=Gpu::new(true)?;GPU.with_borrow_mut(|slot|*slot=Some(gpu));Ok(())}

pub(super) fn shutdown() { GPU.with_borrow_mut(|gpu| { gpu.take(); }); }
#[cfg(test)] pub(super) fn active() -> bool { GPU.with_borrow(|gpu|gpu.is_some()) }
