//! Headless stock-chain integration: edit state, persistence, dimensions and order.
use super::*;
#[test]
fn stock_chain_revision_preview_persistence_and_scaled_order() {
    let _lock=TEST_LOCK.lock().unwrap_or_else(|e|e.into_inner());
    let _runtime=crate::BloodThread::enter().unwrap();
    let root=tempfile::tempdir().unwrap();
    let old={let s=state().lock().unwrap_or_else(|e|e.into_inner());(s.committed.clone(),s.active.clone(),s.load_error.clone())};
    let gray=stock(11,2).iter().map(|&b|char::from(b)).collect::<String>();
    let invert=stock(9,1).iter().map(|&b|char::from(b)).collect::<String>();
    let mut chain=Chain::default(); chain.flags=3;
    chain.stages[0].push(("Invert".into(),invert)); chain.stages[2].push(("Grayscale".into(),gray));
    let revision_before=revision(); install_chain_at(root.path(),chain.clone(),true).unwrap();
    assert!(revision()>revision_before);
    let a=prepared().unwrap();let b=prepared().unwrap();assert!(Arc::ptr_eq(&a,&b));
    changed();let refreshed=prepared().unwrap();assert!(!Arc::ptr_eq(&a,&refreshed));
    let input=vec![10,20,30,255,50,100,150,255];
    shader_gpu::force_failure_for_test(true);
    let (w,h,actual)=process_view_scaled(2,1,input.clone(),4,2,1).unwrap();
    shader_gpu::force_failure_for_test(false);
    assert_eq!((w,h),(4,2));
    let mut pre=input;fallback_stage(2,1,&a.0,&mut pre).unwrap();
    let mut expected=vec![0u8;4*2*4];
    assert_eq!(unsafe{redux_shaders_resize(pre.as_ptr(),pre.len(),expected.as_mut_ptr(),expected.len(),2,1,4,2,1)},1);
    fallback_stage(4,2,&a.1,&mut expected).unwrap();assert_eq!(actual,expected);
    let mut preview=chain.clone();preview.flags=1;install_chain_at(root.path(),preview,false).unwrap();
    let next=prepared().unwrap();assert!(!Arc::ptr_eq(&a,&next));assert!(next.1.is_empty());
    let stored=load_chain_at(root.path()).unwrap();assert_eq!(stored.flags,chain.flags);assert_eq!(stored.stages,chain.stages);
    {let mut s=state().lock().unwrap_or_else(|e|e.into_inner());s.committed=old.0;s.active=old.1;s.load_error=old.2;s.prepared=None;}
}

#[test]
fn editor_updates_matching_profile_and_preserves_other_stages() {
    let _lock=TEST_LOCK.lock().unwrap_or_else(|e|e.into_inner());
    let _runtime=crate::BloodThread::enter().unwrap();
    let root=tempfile::tempdir().unwrap();
    let old={let s=state().lock().unwrap_or_else(|e|e.into_inner());(s.committed.clone(),s.active.clone(),s.load_error.clone())};
    let legacy=stock(9,1).iter().map(|&b|char::from(b)).collect::<String>();
    let invert=stock(11,1).iter().map(|&b|char::from(b)).collect::<String>();
    let gray=stock(11,2).iter().map(|&b|char::from(b)).collect::<String>();
    let mut chain=Chain::default();chain.flags=2;
    chain.stages[0].push(("Invert".into(),legacy.clone()));
    chain.stages[2].push(("Invert".into(),invert.clone()));
    chain.stages[2].push(("INVERT".into(),invert));
    install_chain_at(root.path(),chain,true).unwrap();let before=revision();
    save_shader_at(root.path(),11,"iNvErT",&gray,true).unwrap();
    assert!(revision()>before);
    let saved=load_chain_at(root.path()).unwrap();
    assert_eq!(saved.stages[0][0].1,legacy);
    assert_eq!(saved.stages[2][0].1,gray);assert_eq!(saved.stages[2][1].1,gray);
    let cached=prepared().unwrap();assert_eq!(cached.1,vec![gray.clone(),gray]);
    {let mut s=state().lock().unwrap_or_else(|e|e.into_inner());s.committed=old.0;s.active=old.1;s.load_error=old.2;s.prepared=None;}
}

