//! Headless control availability for the Blood schedule view.
pub(crate) fn add_available(open:bool,eligible:bool,has_fields:bool)->bool {open && eligible && has_fields}
pub(crate) fn can_cancel(state:i32,view_valid:bool)->bool {state==0 && view_valid}
pub(crate) fn status(state:i32)->&'static str {match state {0=>"Pending",1=>"Recording",2=>"Completed",3=>"Failed",4=>"Cancelled",_=>"Unknown"}}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn availability_respects_source_and_status() {
        assert!(!add_available(false,true,true));
        assert!(!add_available(true,false,true));
        assert!(!add_available(true,true,false));
        assert!(add_available(true,true,true));
        assert!(can_cancel(0,true));
        assert!(!can_cancel(0,false));
        for state in [1,2,3,4,-1] {assert!(!can_cancel(state,true));}
        assert_eq!(status(4),"Cancelled");
    }
}
