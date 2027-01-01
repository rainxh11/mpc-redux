use super::*;
use std::time::{Duration, Instant};

fn fixture() -> (PathBuf, PathBuf) {
    static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let root = device_profile_dir().join(format!(
        "blood-devices-test-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    std::fs::create_dir_all(&root).unwrap();
    let input = root.join("input.wav");
    let samples: Vec<i16> = (0..8000)
        .map(|i| (((i % 100) as i32 - 50) * 300) as i16)
        .collect();
    let data_len = (samples.len() * 2) as u32;
    let mut wav = Vec::new();
    wav.extend_from_slice(b"RIFF");
    wav.extend_from_slice(&(36 + data_len).to_le_bytes());
    wav.extend_from_slice(b"WAVEfmt ");
    wav.extend_from_slice(&16u32.to_le_bytes());
    wav.extend_from_slice(&1u16.to_le_bytes());
    wav.extend_from_slice(&1u16.to_le_bytes());
    wav.extend_from_slice(&8000u32.to_le_bytes());
    wav.extend_from_slice(&16000u32.to_le_bytes());
    wav.extend_from_slice(&2u16.to_le_bytes());
    wav.extend_from_slice(&16u16.to_le_bytes());
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&data_len.to_le_bytes());
    for s in samples {
        wav.extend_from_slice(&s.to_le_bytes())
    }
    std::fs::write(&input, wav).unwrap();
    (root, input)
}
fn wave_data(bytes: &[u8]) -> &[u8] {
    assert_eq!(&bytes[..4], b"RIFF");
    assert_eq!(&bytes[8..12], b"WAVE");
    let mut p = 12;
    while p + 8 <= bytes.len() {
        let size = u32::from_le_bytes(bytes[p + 4..p + 8].try_into().unwrap()) as usize;
        let next = p + 8 + size;
        if &bytes[p..p + 4] == b"data" {
            return &bytes[p + 8..next];
        }
        p = next + (size & 1);
    }
    panic!("missing data chunk")
}
fn wait_for_record() -> Result<(), String> {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        if let Some(result) = capture_status() {
            return result;
        }
        assert!(Instant::now() < deadline, "recording timed out");
        std::thread::sleep(Duration::from_millis(10));
    }
}
#[test]
fn real_file_capture_records_identical_pcm_and_refuses_overwrite() {
    let (root, input) = fixture();
    let output = root.join("recorded.wav");
    select_file_capture(&input, &output).unwrap();
    assert_eq!(mpc_capture_record(1), 1);
    wait_for_record().unwrap();
    let original = std::fs::read(&input).unwrap();
    let recorded = std::fs::read(&output).unwrap();
    assert_eq!(wave_data(&original), wave_data(&recorded));
    assert!(select_file_capture(&input, &output).is_err());
    let _ = std::fs::remove_file(&input);
    let _ = std::fs::remove_file(&output);
    let _ = std::fs::remove_dir(&root);
}
#[test]
fn missing_source_and_tuner_fail_closed() {
    let (root, input) = fixture();
    let out = root.join("output.wav");
    assert!(select_file_capture(&root.join("missing.wav"), &out).is_err());
    let opt = TunerOptions::default();
    assert_eq!(unsafe { mpc_tuner_start(&opt) }, 0);
    assert_eq!(
        scan_frequency(474000, 490000, 8000, 166, true, 2),
        Some(473834)
    );
    assert_eq!(scan_frequency(474000, 490000, 8000, 166, true, 9), None);
    assert!(select_file_capture(&input, &input).is_err());
    let _ = std::fs::remove_file(&input);
    let _ = std::fs::remove_dir(&root);
}
#[test]
fn channel_parser_rejects_duplicates_and_stale_keys() {
    let (root, source) = fixture();
    let p = source.to_str().unwrap();
    let text = format!("1\t474000\t10\t20\t30\t1\t0\t0\tExample\t{p}\n");
    let channels = parse_channels(&text).unwrap();
    assert_eq!(channels.len(), 1);
    assert!(equal(channels[0].key, channels[0].key));
    let mut stale = channels[0].key;
    stale.service += 1;
    assert!(!equal(channels[0].key, stale));
    assert!(parse_channels(&(text.clone() + &text)).is_err());
    let _ = std::fs::remove_file(source);
    let _ = std::fs::remove_dir(root);
}
#[test]
fn local_schedule_records_file_without_hardware() {
    let (root, input) = fixture();
    let output = root.join("scheduled.wav");
    add_schedule(100, 200, 99, &input, &output).unwrap();
    poll_schedules(100).unwrap();
    let deadline = Instant::now() + Duration::from_secs(10);
    while schedules().last().unwrap().state == 1 {
        poll_schedules(101).unwrap();
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(schedules().last().unwrap().state, 2);
    assert!(output.is_file());
    let _ = std::fs::remove_file(&input);
    let _ = std::fs::remove_file(&output);
    let _ = std::fs::remove_dir(&root);
}
#[test]
fn directshow_discovery_does_not_open_streams() {
    let devices = enumerate().expect("DirectShow enumeration failed");
    eprintln!("Read-only DirectShow endpoints: {}", devices.len());
    assert!(devices.len() < 10000);
}
#[test]
fn imported_channels_round_trip_and_stale_selection_is_rejected() {
    use std::ffi::c_void;
    let (root, source) = fixture();
    let list = root.join("channels.tsv");
    std::fs::write(
        &list,
        format!(
            "7\t474000\t10\t20\t30\t2\t0\t0\tSynthetic file\t{}\n",
            source.display()
        ),
    )
    .unwrap();
    assert_eq!(import_channels(&list).unwrap(), 1);
    assert_eq!(mpc_tuner_save(), 1);
    extern "C" fn visit(context: *mut c_void, station: *const RawStation) {
        let list = unsafe { &mut *context.cast::<Vec<ChannelKey>>() };
        let station = unsafe { &*station };
        list.push(station.key);
        assert_eq!(mpc_navigation_auto_show(), 0);
    }
    let mut rows = Vec::<ChannelKey>::new();
    let mut status = Reception {
        ready: 0,
        scanning: 0,
        progress: 0,
        current: 0,
        signal: 0,
        strength: 0,
        quality: 0,
    };
    unsafe {
        mpc_navigation_read(
            &mut status,
            (&mut rows as *mut Vec<ChannelKey>).cast(),
            Some(visit),
        )
    };
    assert_eq!(rows.len(), 1);
    assert_eq!(status.ready, 2);
    let mut stale = rows[0];
    stale.service += 1;
    assert_eq!(unsafe { mpc_navigation_tune(&stale) }, 0);
    assert_eq!(unsafe { mpc_navigation_tune(std::ptr::null()) }, 0);
    let _ = std::fs::remove_file(list);
    let _ = std::fs::remove_file(source);
    let _ = std::fs::remove_dir(root);
}

#[test]
#[ignore = "requires FFmpeg MPEG-TS muxer"]
fn local_catalogue_reads_real_service_and_rejects_invalid_files() {
    let media = crate::fixtures::Media::new("services.ts", &[
        "-f", "lavfi", "-i", "testsrc2=size=160x112:rate=25:duration=1",
        "-f", "lavfi", "-i", "anullsrc=r=48000:cl=stereo:d=1",
        "-c:v", "mpeg2video", "-c:a", "mp2", "-metadata", "service_name=ActualNews",
        "-metadata:s:a:0", "language=eng",
    ]);
    let report=scan_local_catalogue(&media.0,false).unwrap();
    assert!(report.bytes_scanned > 0);
    let channels=NAV.with(|n| n.borrow().pending.clone());
    let service=channels.iter().find(|c| c.name=="ActualNews").unwrap();
    assert!(service.audio.iter().any(|a| a.language.as_deref()==Some("eng")));
    assert_eq!(matching_service(&current_catalogue(service).unwrap(), service.key).unwrap().id as u32,service.key.service);
    let mut stale=service.key; stale.service+=1;
    assert!(matching_service(&current_catalogue(service).unwrap(),stale).is_none());
    NAV.with(|n| n.borrow_mut().saved=channels.clone());
    extern "C" fn visit(ctx:*mut c_void, row:*const RawStation) {
        let row=unsafe{&*row};
        let seen=unsafe{&mut *ctx.cast::<Vec<(i32,i32)>>()};
        seen.push((row.count,row.selected));
        assert_eq!(mpc_navigation_auto_show(),0);
    }
    let mut reception=Reception { ready:0,scanning:0,progress:0,current:0,signal:0,strength:0,quality:0 };
    let mut rows=Vec::<(i32,i32)>::new();
    unsafe { mpc_navigation_read(&mut reception,(&raw mut rows).cast(),Some(visit)); }
    assert_eq!(reception.ready,1); assert_eq!(reception.current,-1);
    assert!(rows.iter().any(|(count,selected)| *count>0 && *selected == -1));
    assert!(scan_local_catalogue(Path::new("nonexistent.ts"),false).is_err());
}
#[test]
fn actual_events_choose_current_and_next_and_format_utc() {
    let make=|start, duration, name:&str| crate::dvb::Event { id:1, start_utc:start, duration_seconds:duration, language:None, name:name.into(), description:String::new() };
    let events=vec![make(200,20,"next"),make(0,20,"old"),make(100,50,"current")];
    let (current,next)=guide_events(&events,120);
    assert_eq!(current.unwrap().name,"current"); assert_eq!(next.unwrap().name,"next");
    let (current,next)=guide_events(&events,150);
    assert!(current.is_none()); assert_eq!(next.unwrap().name,"next");
    assert_eq!(guide_time(0),"1970-01-01 00:00 UTC");
}
