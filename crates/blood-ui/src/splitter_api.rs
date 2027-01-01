//! Packet ownership shared by the Blood splitters and the libavcodec adapter.
//! All times are the original stream timestamps rescaled to microseconds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Packet {
    pub stream: i32,
    pub offset: usize,
    pub size: usize,
    pub pts: i64,
    pub dts: i64,
    pub duration: i64,
    pub key: bool,
    /// Start of a compatible but independently encoded physical audio link.
    pub restart_audio: bool,
    pub payload: Option<Box<[u8]>>,
    pub skip: u32,
    pub discard: u32,
}

#[derive(Debug)]
pub struct Index {
    pub format: &'static str,
    pub packets: Vec<Packet>,
    pub(crate) cue_packets: Vec<usize>,
}

pub const LIMIT: usize = 524_288;
pub const UNKNOWN: i64 = i64::MIN;

/// Codec parameters recovered by a Blood reader without probing via libavformat.
/// The kind matches the player ABI (video = 1, audio = 2, subtitle = 3).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Stream {
    pub kind: i32,
    pub codec: String,
    pub extradata: Vec<u8>,
    pub width: u32,
    pub height: u32,
    pub frame_rate: (u32, u32),
    pub aspect: (u32, u32),
    pub sample_rate: u32,
    pub channels: u32,
    pub channel_mask: u64,
    pub bits: u32,
    pub block_align: u32,
    pub initial_padding: u32,
    pub bit_rate: u64,
    pub codec_tag: u32,
    pub time_base: (u32, u32),
    pub language: String,
    pub title: String,
    pub default: bool,
    pub forced: bool,
    pub id: i32,
}

#[derive(Debug)]
pub struct Direct {
    pub index: Index,
    pub streams: Vec<Stream>,
    pub origin_us: i64,
    pub duration_us: i64,
    pub chapters: Vec<(i64, String)>,
}

impl Direct {
    pub fn new(index: Index, streams: Vec<Stream>) -> Self {
        Self { index, streams, origin_us: 0, duration_us: UNKNOWN, chapters: Vec::new() }
    }
}

impl Index {
    pub fn new(format: &'static str) -> Self { Self { format, packets: Vec::new(), cue_packets: Vec::new() } }

    #[allow(clippy::too_many_arguments)]
    pub fn push(&mut self, stream:i32, offset:usize, size:usize, pts:i64, dts:i64, duration:i64, key:bool) -> Option<()> {
        if self.packets.len() >= LIMIT || !(0..1024).contains(&stream) || size == 0 || size > 64*1024*1024 || duration < 0 { return None; }
        offset.checked_add(size)?;
        self.packets.push(Packet { stream,offset,size,pts,dts,duration,key,restart_audio:false,payload:None,skip:0,discard:0 });
        Some(())
    }

    pub fn owned(&mut self, stream:i32, data:Vec<u8>, pts:i64, dts:i64, duration:i64, key:bool)->Option<()> {
        self.push(stream,0,data.len(),pts,dts,duration,key)?;
        self.packets.last_mut()?.payload = Some(data.into_boxed_slice());
        Some(())
    }
}
