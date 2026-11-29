use anyhow::Result;
use windows::{
    Win32::{
        Devices::FunctionDiscovery::PKEY_Device_FriendlyName,
        Media::Audio::*,
        System::Com::{StructuredStorage::*, *},
    },
    core::PWSTR,
};

pub fn devices() -> Result<Vec<(String, String)>> {
    unsafe fn owned(value: PWSTR) -> windows::core::Result<String> {
        let text = unsafe { value.to_string() };
        unsafe { CoTaskMemFree(Some(value.0.cast())) };
        Ok(text?)
    }
    unsafe {
        let enumerator: IMMDeviceEnumerator =
            CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        let devices = enumerator.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE)?;
        let mut entries = Vec::new();
        for n in 0..devices.GetCount()? {
            let device = devices.Item(n)?;
            let id = owned(device.GetId()?)?;
            let store = device.OpenPropertyStore(STGM_READ)?;
            let mut property = store.GetValue(&PKEY_Device_FriendlyName)?;
            let name = PropVariantToStringAlloc(&property).and_then(|ptr| owned(ptr));
            PropVariantClear(&mut property)?;
            entries.push((id, name?));
        }
        Ok(entries)
    }
}

pub(super) fn mpv_name(endpoint: Option<&str>) -> String {
    endpoint.map_or_else(
        || "auto".into(),
        |id| {
            format!(
                "wasapi/{}",
                id.strip_prefix("{0.0.0.00000000}.").unwrap_or(id)
            )
        },
    )
}
