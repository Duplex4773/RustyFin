use super::*;

fn transfer_from_property(value: &CStr) -> Option<Transfer> {
    match value.to_bytes() {
        b"pq" => Some(Transfer::Pq),
        b"hlg" => Some(Transfer::Hlg),
        b"bt.1886" | b"bt.709" | b"srgb" | b"gamma1.8" | b"gamma2.0" | b"gamma2.2"
        | b"gamma2.4" | b"gamma2.6" | b"gamma2.8" => Some(Transfer::Sdr),
        _ => None,
    }
}

// Separate event userdata from the embedded renderer's indexed playback observations.
const FIRST_ID: u64 = 0x10000;
const PROPERTIES: &[(&CStr, c_int)] = &[
    (c"video-params/w", FORMAT_INT64),
    (c"video-params/h", FORMAT_INT64),
    (c"video-params/gamma", FORMAT_STRING),
    (c"video-target-params/gamma", FORMAT_STRING),
];

pub(super) fn observe(handle: Handle, library: &Library) -> Result<()> {
    let observe = unsafe { library.get::<observed::Observe>(b"mpv_observe_property\0")? };
    for (index, &(name, format)) in PROPERTIES.iter().enumerate() {
        check(unsafe { observe(handle, FIRST_ID + index as u64, name.as_ptr(), format) })?;
    }
    Ok(())
}

pub(super) fn update(format: &mut VideoFormat, event: &Event) {
    let dimension = || {
        event
            .property(FORMAT_INT64)
            .and_then(|p| u32::try_from(unsafe { *p.data.cast::<i64>() }).ok())
            .unwrap_or(0)
    };
    let transfer = || event.property_string().and_then(transfer_from_property);
    match event.reply.checked_sub(FIRST_ID) {
        Some(0) => format.width = dimension(),
        Some(1) => format.height = dimension(),
        Some(2) => format.input = transfer(),
        Some(3) => format.target = transfer(),
        _ => {}
    }
}
