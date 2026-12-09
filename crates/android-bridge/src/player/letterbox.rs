use super::{Handle, Renderer};
use crate::letterbox::symmetric_bars;
use anyhow::{Result, ensure};
use libloading::Symbol;
use std::{
    ffi::{CStr, c_char, c_int},
    ptr, slice,
};

pub(super) const MPV_FORMAT_INT64: c_int = 4;
const MPV_FORMAT_NODE_MAP: c_int = 8;
const MPV_FORMAT_BYTE_ARRAY: c_int = 9;

// Layouts from libmpv client.h. The command owns these pointers until we free its result.
#[repr(C)]
union NodeValue {
    integer: i64,
    list: *const NodeList,
    bytes: *const ByteArray,
}

#[repr(C)]
struct Node {
    value: NodeValue,
    format: c_int,
}

#[repr(C)]
struct NodeList {
    count: c_int,
    values: *const Node,
    keys: *const *const c_char,
}

#[repr(C)]
struct ByteArray {
    data: *const u8,
    size: usize,
}

impl Node {
    fn field(&self, key: &CStr) -> Option<&Node> {
        if self.format != MPV_FORMAT_NODE_MAP {
            return None;
        }
        unsafe {
            let map = self.value.list.as_ref()?;
            if map.count <= 0 || map.keys.is_null() || map.values.is_null() {
                return None;
            }
            (0..map.count as usize).find_map(|i| {
                let name = *map.keys.add(i);
                (!name.is_null() && CStr::from_ptr(name) == key).then(|| &*map.values.add(i))
            })
        }
    }

    fn size(&self, field: &CStr) -> Option<usize> {
        let node = self.field(field)?;
        (node.format == MPV_FORMAT_INT64)
            .then(|| usize::try_from(unsafe { node.value.integer }).ok())
            .flatten()
    }

    fn rgba(&self) -> Option<&[u8]> {
        let node = self.field(c"data")?;
        if node.format != MPV_FORMAT_BYTE_ARRAY {
            return None;
        }
        let bytes = unsafe { node.value.bytes.as_ref()? };
        (!bytes.data.is_null() && bytes.size <= isize::MAX as usize)
            .then(|| unsafe { slice::from_raw_parts(bytes.data, bytes.size) })
    }
}

pub(super) fn detect(renderer: &Renderer) -> Result<Option<String>> {
    let dimension = |property| renderer.read::<i64>(property, MPV_FORMAT_INT64);
    let width = dimension(c"video-params/w").unwrap_or(0);
    let height = dimension(c"video-params/h").unwrap_or(0);
    ensure!(width > 0 && height > 0 && dimension(c"video-params/rotate").unwrap_or(0) == 0);
    // Keep any crop authored in the source. The screenshot can already include it.
    if dimension(c"video-params/crop-w").is_some_and(|w| w != width)
        || dimension(c"video-params/crop-h").is_some_and(|h| h != height)
    {
        return Ok(None);
    }
    type Command = unsafe extern "C" fn(Handle, *const *const c_char, *mut Node) -> c_int;
    type Free = unsafe extern "C" fn(*mut Node);
    let args = [
        c"screenshot-raw".as_ptr(),
        c"video".as_ptr(),
        c"rgba".as_ptr(),
        ptr::null(),
    ];
    let mut frame = Node {
        value: NodeValue { integer: 0 },
        format: 0,
    };
    let (handle, lib) = renderer.0.render_context_inputs();
    let bars = unsafe {
        let command: Symbol<Command> = lib.get(b"mpv_command_ret")?;
        let free: Symbol<Free> = lib.get(b"mpv_free_node_contents")?;
        ensure!(command(handle, args.as_ptr(), &mut frame) >= 0);
        let bars = frame.size(c"w").zip(frame.size(c"h")).and_then(|(w, h)| {
            let trim = symmetric_bars(frame.rgba()?, w, h, frame.size(c"stride")?)?;
            // mpv screenshots use display pixels, which can differ from source pixels.
            Some((trim as i64 * height) / h as i64)
        });
        free(&mut frame);
        bars
    };
    Ok(bars
        .filter(|trim| *trim > 0)
        .map(|trim| format!("{width}x{}+0+{trim}", height - 2 * trim)))
}
