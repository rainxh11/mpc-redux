use super::*;

fn mode(hz:u32) -> DEVMODEW {
    let mut m=DEVMODEW::default();
    m.dmSize=mem::size_of::<DEVMODEW>() as u16;
    m.dmFields=DM_BITSPERPEL|DM_PELSWIDTH|DM_PELSHEIGHT|DM_DISPLAYFREQUENCY|DM_DISPLAYORIENTATION;
    m.dmPelsWidth=1920; m.dmPelsHeight=1080; m.dmBitsPerPel=32; m.dmDisplayFrequency=hz;
    m
}
#[test]
fn synthetic_modes_select_frequency_and_preserve_geometry() {
    let _blood=crate::BloodThread::enter().unwrap();
    let original=mode(60);
    let mut wrong_geometry=mode(24); wrong_geometry.dmPelsWidth=1280;
    let mut missing_field=mode(24); missing_field.dmFields &= !DM_DISPLAYFREQUENCY;
    let result=select_mode(&original,(24,1),[mode(72),wrong_geometry,missing_field,mode(48)]).unwrap();
    assert_eq!(result.dmDisplayFrequency,48);
    assert!(same_geometry(&original,&result));
    assert_eq!(result.dmFields,original.dmFields);
    assert!(select_mode(&mode(72),(24,1),[mode(48),mode(72),mode(96)]).is_none());
    assert_eq!(select_mode(&original,(24000,1001),[mode(48),mode(60)]).unwrap().dmDisplayFrequency,48);
    assert!(select_mode(&original,(0,1),[mode(48)]).is_none());
    assert!(select_mode(&original,(24,1),[mode(60)]).is_none());
}
#[test]
fn switching_and_restore_keep_saved_state_on_failed_or_unsafe_restore() {
    let _blood=crate::BloodThread::enter().unwrap();
    unsafe {
        assert_eq!(redux_display_actions(1,1,0,1,1,0,1),2);
        assert_eq!(redux_display_actions(1,1,1,1,1,0,1),0);
        assert_eq!(redux_display_actions(0,0,1,0,1,1,1),1);
        assert_eq!(redux_display_actions(1,1,1,0,1,1,0),1);
        assert_eq!(redux_display_actions(1,1,0,1,1,1,1),0);
        assert_eq!(redux_display_can_restore(0,1),1);
        assert_eq!(redux_display_can_restore(1,1),0);
        assert_eq!(redux_display_can_restore(0,0),0);
        assert_eq!(redux_display_keep_saved(1,0),1);
        assert_eq!(redux_display_keep_saved(1,1),0);
        assert_eq!(redux_display_keep_saved(0,0),0);
    }
}
