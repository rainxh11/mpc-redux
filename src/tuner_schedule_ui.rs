//! Blood-only schedule controls; native builds do not reference this ABI.
use super::*;
#[path = "tuner_schedule_controls.rs"]
mod controls;
use controls::{add_available,can_cancel,status};

#[derive(Clone,PartialEq)]
struct Source { id:u64,name:String,source:String,eligible:bool,reason:String,key:(i32,u32,u32,u32,u32) }
#[derive(Clone,PartialEq)]
struct Entry { id:u64,start:i64,end:i64,state:i32,channel:String,destination:String }
unsafe extern "C" {
    fn mpc_tuner_schedule_sources(ctx:*mut c_void,visit:extern "C" fn(*mut c_void,u64,*const u16,*const u16,i32,*const u16,i32,u32,u32,u32,u32),revision:*mut u64)->i32;
    fn mpc_tuner_schedule_read(ctx:*mut c_void,visit:extern "C" fn(*mut c_void,u64,i64,i64,i32,*const u16,*const u16),revision:*mut u64)->i32;
    fn mpc_tuner_schedule_add(index:u64,revision:u64,start:i64,end:i64,destination:*const u16)->u64;
    fn mpc_tuner_schedule_cancel(id:u64,revision:u64)->i32;
}

pub(super) struct Panel {
    pub open:bool,
    fields:[Entity<Input>;3],
    sources:Vec<Source>, source_revision:u64, selected:Option<u64>,
    entries:Vec<Entry>, revision:u64,
    pub error:String,
    refreshed:std::time::Instant,
}
impl Panel {
    pub fn new(theme:&Theme,cx:&mut Context<Tuner>)->Self {
        let fields=["","",""] .map(|value| {
            let field=cx.new(Input::new);
            field.update(cx,|input,cx|{input.set_theme(theme,cx);input.reset(value.to_string(),cx);});
            field
        });
        Self{open:false,fields,sources:Vec::new(),source_revision:0,selected:None,entries:Vec::new(),revision:0,error:String::new(),refreshed:std::time::Instant::now()}
    }
    pub fn theme(&mut self,theme:&Theme,cx:&mut Context<Tuner>) {for field in &self.fields {field.update(cx,|input,cx|input.set_theme(theme,cx));}}
    pub fn tick(&mut self)->bool {if self.open && self.refreshed.elapsed()>=Duration::from_secs(2) {self.refresh();true}else{false}}
    pub fn refresh(&mut self) {
        extern "C" fn source(ctx:*mut c_void,id:u64,name:*const u16,path:*const u16,eligible:i32,reason:*const u16,pref:i32,frequency:u32,service:u32,transport:u32,network:u32) {
            let rows=unsafe{&mut *ctx.cast::<Vec<Source>>()};
            rows.push(Source{id,name:unsafe{crate::backend::label(name)},source:unsafe{crate::backend::label(path)},eligible:eligible!=0,reason:unsafe{crate::backend::label(reason)},key:(pref,frequency,service,transport,network)});
        }
        extern "C" fn entry(ctx:*mut c_void,id:u64,start:i64,end:i64,state:i32,channel:*const u16,destination:*const u16) {
            let rows=unsafe{&mut *ctx.cast::<Vec<Entry>>()};
            rows.push(Entry{id,start,end,state,channel:unsafe{crate::backend::label(channel)},destination:unsafe{crate::backend::label(destination)}});
        }
        let mut sources:Vec<Source>=Vec::new();let mut entries:Vec<Entry>=Vec::new();let(mut source_revision,mut revision)=(0,0);
        let a=unsafe{mpc_tuner_schedule_sources((&mut sources as *mut Vec<Source>).cast(),source,&mut source_revision)};
        let b=unsafe{mpc_tuner_schedule_read((&mut entries as *mut Vec<Entry>).cast(),entry,&mut revision)};
        if a==0 || b==0 {self.source_revision=0;self.revision=0;self.selected=None;self.error="Could not read schedules; existing data was preserved.".into();}
        else {
            if self.selected.is_some_and(|id|self.sources.iter().find(|s|s.id==id) != sources.iter().find(|s|s.id==id && s.eligible)) {self.selected=None;}
            self.sources=sources;self.source_revision=source_revision;self.entries=entries;self.revision=revision;
        }
        self.refreshed=std::time::Instant::now();
    }
    fn add(&mut self,cx:&mut Context<Tuner>) {
        let Some(id)=self.selected else{return};
        let start=self.fields[0].read(cx).content.trim().parse::<i64>();
        let end=self.fields[1].read(cx).content.trim().parse::<i64>();
        let destination=self.fields[2].read(cx).content.trim().to_owned();
        let (Ok(start),Ok(end))=(start,end) else {self.error="Enter start and end as UTC Unix seconds.".into();return};
        let wide:Vec<u16>=destination.encode_utf16().chain([0]).collect();
        if unsafe{mpc_tuner_schedule_add(id,self.source_revision,start,end,wide.as_ptr())}==0 {self.error="Could not add schedule. Check the channel, times and new output path.".into();}
        else {self.error.clear();self.refresh();}
    }
    fn cancel(&mut self,id:u64) {
        if unsafe{mpc_tuner_schedule_cancel(id,self.revision)}==0 {self.error="The schedule changed or can no longer be cancelled.".into();}
        else {self.error.clear();self.refresh();}
    }
    pub fn content(&self,t:&Theme,w:&Window,cx:&Context<Tuner>)->impl IntoElement {
        let source_ok=self.selected.is_some_and(|id|self.sources.iter().any(|s|s.id==id && s.eligible));
        let has_fields=self.fields.iter().all(|f|!f.read(cx).content.trim().is_empty());
        let fields=["Start (UTC Unix seconds)","End (UTC Unix seconds)","New destination path"];
        let mut body=div().id("schedule-content").flex_1().min_h_0().overflow_y_scroll().px(px(18.)).py(px(10.)).flex().flex_col().gap(px(8.));
        body=body.child(div().typeset(Type::Help).text_color(rgb(t.muted)).child("Schedules copy the entire local transport source, including other services. Live tuner recording is not supported yet."));
        if !self.sources.iter().any(|s|s.eligible) {
            body=body.child(div().text_color(rgb(t.muted)).child("No eligible local-file channel is available. Save a verified local channel first."));
        }
        body=body.children(self.sources.iter().map(|s| {
            let id=s.id;let label=if s.eligible {s.name.clone()} else {format!("{} — {}",s.name,s.reason)};
            div().id(("schedule-source",id as usize)).role(Role::Button).aria_label(label.clone()).px(px(8.)).py(px(4.))
                .bg(rgb(if self.selected==Some(id){t.raised}else{t.base})).when(!s.eligible,|v|v.opacity(0.55))
                .child(label).when(s.eligible,|v|v.cursor_pointer().on_click(cx.listener(move |this,_,_,cx|{this.schedule.selected=Some(id);cx.notify();})))
        }));
        body=body.children(fields.into_iter().enumerate().map(|(i,label)| {
            let input=&self.fields[i];let focus=input.read(cx).focus.clone();let focused=focus.is_focused(w);
            div().flex().flex_col().gap(px(4.)).child(div().typeset(Type::Help).child(label))
                .child(div().id(("schedule-field",i)).border_1().border_color(rgb(if focused{t.accent}else{t.edge})).px(px(8.)).py(px(4.))
                    .on_mouse_down(MouseButton::Left,move|_,w,cx|w.focus(&focus,cx)).child(input.clone()))
        }));
        let enabled=add_available(self.open,source_ok,has_fields);
        body=body.child(button("schedule-add","Add schedule",t,enabled).child("Add schedule").when(enabled,|v|v.on_click(cx.listener(|this,_,_,cx|{this.schedule.add(cx);cx.notify();}))));
        for e in &self.entries {
            let id=e.id;let can=can_cancel(e.state,self.revision!=0);
            body=body.child(row().gap(px(8.)).child(div().flex_1().min_w_0().child(format!("{} · {}–{} UTC · {} · {}",e.channel,e.start,e.end,status(e.state),e.destination)))
                .child(div().id(("schedule-cancel",id as usize)).role(Role::Button).aria_label("Cancel schedule").px(px(8.)).py(px(4.))
                    .when(!can,|v|v.opacity(0.5)).child("Cancel").when(can,|v|v.cursor_pointer().on_click(cx.listener(move|this,_,_,cx|{this.schedule.cancel(id);cx.notify();})))));
        }
        if !self.error.is_empty() {body=body.child(div().text_color(rgb(t.accent)).child(self.error.clone()));}
        body
    }
}

