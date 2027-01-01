//! Logical service selection for MPEG transport files.
use crate::{decode::TrackKind, pipeline::Selection, with_player};
use std::path::Path;

unsafe extern "C" {
    fn redux_program_stream(rows:*const i32,len:usize,service:i32,kind:i32,pid:i32,preferred:i32)->i32;
}

#[derive(Default)]
pub(crate) struct Programs(pub Vec<[i32;4]>);

impl Programs {
    pub fn track(&self,service:u16,kind:i32,pid:Option<u16>,preferred:Option<i32>)->Option<i32> {
        let index=unsafe{redux_program_stream(self.0.as_ptr().cast(),self.0.len()*4,
            service.into(),kind,pid.map(i32::from).unwrap_or(-1),preferred.unwrap_or(-1))};
        (index>=0).then_some(index)
    }
    pub fn resolve(&self,request:Option<(u16,Option<u16>)>,selection:&mut Selection)->Result<(),String> {
        let automatic = selection.video.or(selection.audio).and_then(|stream| {
            self.0.iter().find(|r|r[1]==stream).map(|r|(r[0] as u16,None))
        });
        let Some((service,pid))=request.or(automatic) else {return Ok(())};
        let video=self.track(service,1,None,selection.video);
        let audio=self.track(service,2,pid,selection.audio);
        if (video.is_none() && audio.is_none()) || (pid.is_some() && audio.is_none()) {
            return Err("The selected broadcast service or audio stream is unavailable.".into());
        }
        selection.video=video;
        selection.audio=audio;
        selection.subtitle=self.track(service,3,None,selection.subtitle);
        Ok(())
    }
    fn active(&self, video:i64, audio:i64)->Option<(u16,Option<u16>)> {
        let first=i32::try_from(if video>=0 {video} else {audio}).ok()?;
        self.0.iter().filter(|r|r[1]==first).find_map(|r| {
            let id=u16::try_from(r[0]).ok()?;
            let pid=if audio>=0 {
                let a=self.0.iter().find(|t| t[0]==r[0] && t[3]==2 && i64::from(t[1])==audio)?;
                Some(u16::try_from(a[2]).ok()?)
            } else { None };
            Some((id,pid))
        })
    }
}

/// Acceptance starts asynchronous opening. Only the decoder can verify that
/// the service and PID in the catalogue still occur in the file.
pub fn open_service(path:&str,service_id:u16,audio_pid:Option<u16>)->bool {
    if service_id==0 || audio_pid.is_some_and(|pid|pid>=8191) ||
        !crate::sidecar::valid_local(Path::new(path)) || !Path::new(path).is_file() {return false}
    with_player(|p| {
        if !p.playlist.open(&[path.to_owned()]) {return false}
        p.load_service(0,Some((service_id,audio_pid)))
    })
}

/// A tuner handoff is valid only during an explicit channel selection.
/// It is never a playlist URL or a restorable recent file.
pub fn open_broadcast_service(path:&str, service_id:u16, audio_pid:Option<u16>)->bool {
    if path.is_empty() || service_id==0 || audio_pid.is_some_and(|pid|pid>=8191) {return false}
    with_player(|p| p.tune_live(path.to_owned(),(service_id,audio_pid)))
}

pub fn active_service()->Option<(String,u16,Option<u16>)> {
    with_player(|p| {
        let s=p.transport.state();
        if s.load!=2 {return None;}
        p.programs.active(s.video,s.audio).map(|(id,pid)|(p.source.clone(),id,pid))
    })
}

pub fn select_service_audio(path:&str,service_id:u16,audio_pid:u16)->bool {
    with_player(|p|{
        let s=p.transport.state();
        if s.load!=2 || !p.source.eq_ignore_ascii_case(path) ||
            p.programs.active(s.video,s.audio).map(|(id,_)|id)!=Some(service_id) {return false}
        let Some(track)=p.programs.track(service_id,2,Some(audio_pid),None) else {return false};
        p.select_stream(TrackKind::Audio,Some(track))
    })
}
