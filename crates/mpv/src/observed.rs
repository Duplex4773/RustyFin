use super::*;
use std::{collections::HashMap, sync::Arc};

const PROPERTIES: &[(&CStr, c_int)] = &[
    (c"pause", FORMAT_FLAG),
    (c"paused-for-cache", FORMAT_FLAG),
    (c"seeking", FORMAT_FLAG),
    (c"time-pos", FORMAT_DOUBLE),
    (c"duration", FORMAT_DOUBLE),
    (c"demuxer-cache-time", FORMAT_DOUBLE),
    (c"demuxer-cache-state", FORMAT_NODE),
    (c"track-list", FORMAT_NODE),
    (c"current-ao", FORMAT_STRING),
    (c"audio-out-params/format", FORMAT_STRING),
    (c"audio-out-params/channels", FORMAT_STRING),
    (c"audio-params/format", FORMAT_STRING),
    (c"audio-params/channel-count", FORMAT_DOUBLE),
    (c"current-tracks/audio/decoder", FORMAT_STRING),
    (c"aid", FORMAT_STRING),
    (c"osd-width", FORMAT_DOUBLE),
    (c"osd-height", FORMAT_DOUBLE),
    (c"osd-dimensions/ml", FORMAT_DOUBLE),
    (c"osd-dimensions/mr", FORMAT_DOUBLE),
    (c"osd-dimensions/mt", FORMAT_DOUBLE),
    (c"osd-dimensions/mb", FORMAT_DOUBLE),
    (c"video-out-params/w", FORMAT_DOUBLE),
    (c"hwdec-current", FORMAT_STRING),
    (c"video-out-params/h", FORMAT_DOUBLE),
    (c"video-out-params/rotate", FORMAT_DOUBLE),
];

pub(super) type Observe = unsafe extern "C" fn(Handle, u64, *const c_char, c_int) -> c_int;

#[derive(Default)]
pub(super) struct Tracks {
    pub(super) audio: Vec<NativeTrack>,
    pub(super) subtitles: Vec<NativeTrack>,
}

#[derive(Clone)]
pub(super) struct NativeTrack {
    pub(super) ff_index: Option<u32>,
    pub(super) id: String,
}

impl Tracks {
    fn from_node(node: &Node) -> Option<Self> {
        let mut tracks = Self::default();
        for entry in node.array()? {
            if entry.field(b"external").and_then(Node::flag) == Some(true) {
                continue;
            }
            let list = match entry
                .field(b"type")
                .and_then(Node::string)
                .map(CStr::to_bytes)
            {
                Some(b"audio") => &mut tracks.audio,
                Some(b"sub") => &mut tracks.subtitles,
                _ => continue,
            };
            list.push(NativeTrack {
                ff_index: entry
                    .field(b"ff-index")
                    .and_then(Node::integer)
                    .and_then(|n| n.try_into().ok()),
                id: entry.field(b"id")?.integer()?.to_string(),
            });
        }
        (!tracks.audio.is_empty() || !tracks.subtitles.is_empty()).then_some(tracks)
    }
}

/// The render thread consumes property-change events. Synchronous getters can
/// wait on the same video output whose frame this thread needs to render.
#[derive(Default)]
pub(super) struct ObservedPlayback {
    numbers: HashMap<&'static CStr, f64>,
    strings: HashMap<&'static CStr, String>,
    flags: HashMap<&'static CStr, bool>,
    pub(super) ranges: Arc<[BufferedRange]>,
    pub(super) tracks: Option<Tracks>,
    pub(super) audio_track_changed_at: Option<Instant>,
}

impl ObservedPlayback {
    pub(super) fn register(handle: Handle, library: &Library, paused: bool) -> Result<Self> {
        let observe: Observe = unsafe { *library.get(b"mpv_observe_property\0")? };
        for (index, &(name, format)) in PROPERTIES.iter().enumerate() {
            check(unsafe { observe(handle, index as u64, name.as_ptr(), format) })
                .with_context(|| format!("Observing mpv {}", name.to_string_lossy()))?;
        }
        let mut state = Self::default();
        state.flags.insert(c"pause", paused);
        Ok(state)
    }

    pub(super) fn property_changed(&mut self, event: &Event) {
        let Some(&(name, format)) = PROPERTIES.get(event.reply as usize) else {
            return;
        };
        let property = event.property(format);
        match format {
            FORMAT_FLAG => {
                if let Some(property) = property {
                    self.flags
                        .insert(name, unsafe { *property.data.cast::<c_int>() } != 0);
                } else if name != c"pause" {
                    self.flags.remove(name);
                }
            }
            FORMAT_DOUBLE => {
                let value = property.map(|p| unsafe { *p.data.cast::<f64>() });
                if let Some(value) = value.filter(|value| value.is_finite()) {
                    self.numbers.insert(name, value);
                } else {
                    self.numbers.remove(name);
                }
            }
            FORMAT_STRING => self.read_string(name, event),
            FORMAT_NODE => {
                let node = property.map(|p| unsafe { &*p.data.cast::<Node>() });
                match name.to_bytes() {
                    b"track-list" => self.tracks = node.and_then(Tracks::from_node),
                    b"demuxer-cache-state" => {
                        self.ranges = node
                            .map_or_else(Vec::new, super::node_buffered_ranges)
                            .into();
                    }
                    _ => {}
                }
            }
            _ => {}
        }
    }

    pub(super) fn flag(&self, name: &CStr) -> bool {
        self.flags.get(name).copied().unwrap_or_default()
    }

    pub(super) fn number(&self, name: &CStr) -> Option<f64> {
        self.numbers.get(name).copied()
    }

    pub(super) fn string(&self, name: &CStr) -> Option<&str> {
        self.strings.get(name).map(String::as_str)
    }

    pub(super) fn read_string(&mut self, name: &'static CStr, event: &Event) {
        if let Some(value) = event.property_string() {
            let value = value.to_string_lossy();
            if name == c"aid" && self.string(name).is_some_and(|previous| previous != value) {
                self.audio_track_changed_at = Some(Instant::now());
            }
            self.strings.insert(name, value.into_owned());
        } else {
            self.strings.remove(name);
        }
    }
}
