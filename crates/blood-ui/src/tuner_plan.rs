//! Checked Blood frequency plan. No BDA device is opened by this module.
unsafe extern "C" {
    fn redux_tuner_plan_count(first:i32,last:i32,bandwidth:i32,offset:i32,use_offset:i32)->u64;
    fn redux_tuner_plan_frequency(first:i32,last:i32,bandwidth:i32,offset:i32,use_offset:i32,index:u64)->i32;
    fn redux_tuner_progress(done:u64,total:u64)->i32;
    fn redux_tuner_transition(state:i32,event:i32)->i32;
}
#[derive(Clone,Copy,Debug)]
pub struct Plan { pub first:i32, pub last:i32, pub bandwidth:i32, pub offset:i32, pub use_offset:bool }
impl Plan {
    pub fn len(self)->u64 { unsafe { redux_tuner_plan_count(self.first,self.last,self.bandwidth,self.offset,self.use_offset.into()) } }
    pub fn is_empty(self)->bool { self.len()==0 }
    pub fn frequency(self,index:u64)->Option<i32> { let value=unsafe { redux_tuner_plan_frequency(self.first,self.last,self.bandwidth,self.offset,self.use_offset.into(),index) }; (value>=0).then_some(value) }
}
pub fn progress(done:u64,total:u64)->Option<i32> { let value=unsafe { redux_tuner_progress(done,total) }; (value>=0).then_some(value) }
pub fn transition(state:i32,event:i32)->Option<i32> { let value=unsafe { redux_tuner_transition(state,event) }; (value>=0).then_some(value) }
#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn plan_and_cancellation_use_blood_policy() {
        let plan=Plan{first:474000,last:490000,bandwidth:8000,offset:166,use_offset:true};
        assert_eq!(plan.len(),9); assert_eq!(plan.frequency(2),Some(473834)); assert_eq!(plan.frequency(9),None);
        assert_eq!(progress(3,9),Some(33)); assert_eq!(progress(u64::MAX,u64::MAX),None);
        assert_eq!(transition(0,0),Some(1)); assert_eq!(transition(1,2),Some(3)); assert_eq!(transition(3,2),None);
    }
}
