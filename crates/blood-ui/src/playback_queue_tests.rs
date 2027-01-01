use super::*;

fn picture() -> Picture { Picture{width:1,height:1,bgra:vec![0;4],raw:None,timestamp:0} }
#[test]
fn real_queue_limits_and_event_routing_are_exact() {
    let _blood=crate::BloodThread::enter().unwrap();
    settings::set("video_prefetch_frames",2);
    let mut q=Queue::default();
    assert!(q.can_receive(false));
    q.video.push_back(picture());q.video.push_back(picture());
    assert!(!q.can_receive(false));assert!(q.can_receive(true));
    q.video.clear();q.video_bytes=64*1024*1024-1;
    assert!(q.can_receive(false));q.video_bytes+=1;assert!(!q.can_receive(false));
    for _ in 0..95 {q.audio.push_back((0,vec![0.0,0.0],None));}
    assert!(q.can_receive(true));q.audio.push_back((0,vec![0.0,0.0],None));
    assert!(!q.can_receive(false));assert!(!q.can_receive(true));
    let audio=Frame::Audio{timestamp_ms:0,samples:vec![0.0,0.0]};
    let stale=Event::Decoded(4,audio.clone(),None,None);
    assert!(!queue_event_allowed(&stale,5,false));
    assert!(queue_event_allowed(&stale,4,true));
    assert!(queue_event_allowed(&Event::Failed(4,"failed".into()),5,false));
    assert!(!queue_event_allowed(&Event::VideoInfo(5,false,vec![]),5,true));
    assert_eq!(queue_frame_route(&audio,false,false),2);
    assert_eq!(queue_frame_route(&audio,false,true),3);
    assert_eq!(queue_frame_route(&audio,true,true),4);
    assert_eq!(queue_frame_route(&audio,true,false),0);
}

#[test]
fn real_player_seek_and_rate_changes_reset_only_required_buffers() {
    let _blood=crate::BloodThread::enter().unwrap();
    let mut p=Player::default();
    let generation=p.transport.open();
    assert!(p.transport.ready(generation,10_000,0));
    p.sync_transport();
    p.queue.audio.push_back((0,vec![0.2,0.2],None));
    p.queue.video.push_back(picture());
    p.queue.video_bytes=4;p.queue.pcm.extend([1,2,3,4]);
    assert!(p.transport.rate(40,0));p.sync_transport();
    assert_eq!(p.queue.pcm.len(),4);
    assert_eq!(p.queue.audio.len(),1);
    assert!(p.transport.rate(100,0));p.sync_transport();
    assert!(p.queue.pcm.is_empty());
    assert_eq!(p.queue.audio.len(),1);
    p.queue.pcm.extend([5,6]);
    assert!(p.transport.seek(1200,0));p.sync_transport();
    assert_eq!(p.queue.target,1200);
    assert!(p.queue.priming);
    assert!(p.queue.audio.is_empty() && p.queue.video.is_empty() && p.queue.pcm.is_empty());
    assert_eq!(p.queue.video_bytes,0);
    assert_eq!(p.queue.serial,p.transport.state().serial);
    unsafe {
        assert_eq!(redux_playback_queue_eof(100,100,100,1,0,0,0,0,1),1);
        assert_eq!(redux_playback_queue_eof(100,100,100,1,0,1,0,0,1),0);
        assert_eq!(redux_playback_queue_eof(100,100,100,1,0,0,0,0,0),0);
    }
}

#[test]
fn preroll_drops_old_frames_and_exact_seek_rejects_overlap() {
    let _blood=crate::BloodThread::enter().unwrap();
    let mut p=Player::default();let generation=p.transport.open();
    assert!(p.transport.ready(generation,10_000,0));
    assert!(p.transport.seek(1000,0));p.sync_transport();
    for timestamp in [950,980,1040] {
        let mut frame=picture();frame.timestamp=timestamp;p.queue.video_bytes+=frame.bgra.len();p.queue.video.push_back(frame);
    }
    p.video_due();
    assert_eq!(p.presented.as_ref().map(|p|p.timestamp),Some(980));
    assert_eq!(p.dropped,1);assert_eq!(p.queue.video.front().unwrap().timestamp,1040);
    assert!(p.transport.seek(1000,0));p.sync_transport();
    p.queue.exact_frame=true;
    for timestamp in [980,1000,1040] {
        let mut frame=picture();frame.timestamp=timestamp;p.queue.video_bytes+=frame.bgra.len();p.queue.video.push_back(frame);
    }
    p.video_due();
    assert_eq!(p.presented.as_ref().map(|p|p.timestamp),Some(1000));
    assert_eq!(p.queue.video.front().unwrap().timestamp,1040);
    assert!(!p.queue.priming && !p.queue.exact_frame);
}

#[test]
fn raw_video_bytes_are_counted_with_bgra() {
    let mut p=picture();
    let raw=crate::decode::RawVideoFrame{width:1,height:1,pixel_format:"p010le".into(),bit_depth:10,
        planes:vec![crate::decode::RawVideoPlane{data:vec![0;2],row_bytes:2,height:1},crate::decode::RawVideoPlane{data:vec![0;4],row_bytes:4,height:1}],
        color_range:1,color_matrix:9,color_transfer:16,color_primaries:9,chroma_location:1,dolby_vision:false,mastering:None,content_light:None,
        timestamp_ms:0,duration_ms:40,timestamp_known:true,interlaced:false,top_field_first:false,hardware_downloaded:false,materialized:false};
    p.raw=Some(raw);assert_eq!(p.queued_bytes(),10);
    let _blood=crate::BloodThread::enter().unwrap();
    let mut player=Player::default();let generation=player.transport.open();
    assert!(player.transport.ready(generation,10_000,0));player.sync_transport();
    player.queue.video_bytes=p.queued_bytes();player.queue.video.push_back(p);
    player.video_due();assert_eq!(player.queue.video_bytes,0);
    assert!(player.presented.as_ref().unwrap().raw.is_some());
    assert!(player.transport.seek(1000,0));player.sync_transport();
    assert!(player.queue.video.is_empty());assert_eq!(player.queue.video_bytes,0);
}
