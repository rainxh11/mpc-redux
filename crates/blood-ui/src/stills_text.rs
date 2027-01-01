//! Windowless native glyph masks for sheet metadata and time labels.
use std::{ffi::c_void,ptr};
type Handle=*mut c_void;
#[repr(C)] struct Header{size:u32,width:i32,height:i32,planes:u16,bits:u16,compression:u32,image:u32,x:i32,y:i32,used:u32,important:u32}
#[repr(C)] struct Info{header:Header,colors:[u32;1]}
#[repr(C)] struct Rect{left:i32,top:i32,right:i32,bottom:i32}
#[link(name="gdi32")] unsafe extern "system" {fn CreateCompatibleDC(dc:Handle)->Handle;fn DeleteDC(dc:Handle)->i32;fn CreateDIBSection(dc:Handle,info:*const Info,usage:u32,bits:*mut *mut c_void,section:Handle,offset:u32)->Handle;fn SelectObject(dc:Handle,obj:Handle)->Handle;fn DeleteObject(obj:Handle)->i32;fn CreateFontW(height:i32,width:i32,esc:i32,orient:i32,weight:i32,italic:u32,underline:u32,strike:u32,charset:u32,out:u32,clip:u32,quality:u32,pitch:u32,face:*const u16)->Handle;fn SetTextColor(dc:Handle,color:u32)->u32;fn SetBkMode(dc:Handle,mode:i32)->i32;fn GdiFlush()->i32;}
#[link(name="user32")] unsafe extern "system"{fn DrawTextW(dc:Handle,text:*const u16,count:i32,rect:*mut Rect,flags:u32)->i32;}
unsafe extern "C" {fn redux_stills_label_layout(w:u32,h:u32,kind:u32,x:u32,y:u32,rw:u32,rh:u32,out:*mut u32,len:usize)->u32;fn redux_stills_ink(dst:*mut u8,dl:usize,dw:u32,dh:u32,mask:*const u8,ml:usize,mw:u32,mh:u32,x:u32,y:u32,color:u32,opacity:u32,outline:u32)->u32;}
struct Surface{dc:Handle,bitmap:Handle,old_bitmap:Handle,font:Handle,old_font:Handle}
impl Drop for Surface {fn drop(&mut self){unsafe{if !self.old_font.is_null(){SelectObject(self.dc,self.old_font);}if !self.old_bitmap.is_null(){SelectObject(self.dc,self.old_bitmap);}if !self.font.is_null(){DeleteObject(self.font);}if !self.bitmap.is_null(){DeleteObject(self.bitmap);}if !self.dc.is_null(){DeleteDC(self.dc);}}}}
pub(super) fn draw(dst:&mut [u8],width:u32,height:u32,kind:u32,cell:[u32;4],text:&str)->Result<(),String>{
 let mut bounds=[0u32;4];
 if unsafe{redux_stills_label_layout(width,height,kind,cell[0],cell[1],cell[2],cell[3],bounds.as_mut_ptr(),4)}!=1 {return if kind==2{Ok(())}else{Err("Invalid sheet annotation layout.".into())}}
 let [x,y,w,h]=bounds;let len=(w as usize).checked_mul(h as usize).and_then(|n|n.checked_mul(4)).ok_or("Annotation too large")?;
 let chars:Vec<u16>=text.encode_utf16().collect();if chars.is_empty(){return Ok(())}if chars.len()>i32::MAX as usize{return Err("Annotation too long.".into())}
 unsafe{
  let mut s=Surface{dc:CreateCompatibleDC(ptr::null_mut()),bitmap:ptr::null_mut(),old_bitmap:ptr::null_mut(),font:ptr::null_mut(),old_font:ptr::null_mut()};if s.dc.is_null(){return Err("Cannot create annotation context.".into())}
  let info=Info{header:Header{size:40,width:w as i32,height:-(h as i32),planes:1,bits:32,compression:0,image:0,x:0,y:0,used:0,important:0},colors:[0]};let mut bits=ptr::null_mut();s.bitmap=CreateDIBSection(s.dc,&info,0,&mut bits,ptr::null_mut(),0);if s.bitmap.is_null()||bits.is_null(){return Err("Cannot create annotation mask.".into())}s.old_bitmap=SelectObject(s.dc,s.bitmap);if s.old_bitmap.is_null()||s.old_bitmap as isize == -1{s.old_bitmap=ptr::null_mut();return Err("Cannot select annotation mask.".into())}ptr::write_bytes(bits,0,len);
  let (size,weight)=match kind{0=>(14,400),1=>(if width>=550{50}else{34},700),_=>(16,700)};let face:Vec<u16>="Arial\0".encode_utf16().collect();s.font=CreateFontW(-size,0,0,0,weight,0,0,0,1,0,0,4,0,face.as_ptr());if s.font.is_null(){return Err("Cannot create annotation font.".into())}s.old_font=SelectObject(s.dc,s.font);if s.old_font.is_null()||s.old_font as isize == -1{s.old_font=ptr::null_mut();return Err("Cannot select annotation font.".into())}SetTextColor(s.dc,0xffffff);SetBkMode(s.dc,1);
  let mut rect=Rect{left:0,top:0,right:w as i32,bottom:h as i32};let flags=0x800|if kind==0 {0} else {0x2|0x4|0x20};
  if DrawTextW(s.dc,chars.as_ptr(),chars.len() as i32,&mut rect,flags)==0{return Err("Cannot draw sheet annotation.".into())}GdiFlush();let raw=std::slice::from_raw_parts(bits.cast::<u8>(),len);let mask:Vec<u8>=raw.chunks_exact(4).map(|p|p[0]).collect();
  let (color,opacity,outline)=match kind{0=>(0x202020,255,0),1=>(0xffffff,255,0),_=>(0xffffff,128,1)};
  if redux_stills_ink(dst.as_mut_ptr(),dst.len(),width,height,mask.as_ptr(),mask.len(),w,h,x,y,color,opacity,outline)!=1{return Err("Cannot composite sheet annotation.".into())}
 }
 Ok(())
}
