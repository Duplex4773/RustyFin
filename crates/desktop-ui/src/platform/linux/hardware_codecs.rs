use super::{Adapter, Codec};
use std::{fs, path::Path};

#[path = "hardware_codecs/nvdec.rs"]
mod nvdec;
#[path = "hardware_codecs/vaapi.rs"]
mod vaapi;

pub(crate) fn scan() -> Vec<Adapter> {
    let vaapi = vaapi::Api::load().ok();
    let mut adapters: Vec<_> = fs::read_dir("/dev/dri")
        .into_iter()
        .flatten()
        .filter_map(Result::ok)
        .filter_map(|entry| {
            let node = entry.file_name();
            let node = node.to_str()?.strip_prefix("renderD")?;
            node.parse::<u32>().ok()?;
            let sysfs = Path::new("/sys/class/drm")
                .join(entry.file_name())
                .join("device");
            let vendor = fs::read_to_string(sysfs.join("vendor")).unwrap_or_default();
            let vendor = match vendor.trim() {
                "0x8086" => "Intel",
                "0x1002" => "AMD",
                "0x10de" => "NVIDIA",
                _ => "Graphics adapter",
            };
            let name = fs::read_to_string(sysfs.join("product_name"))
                .ok()
                .filter(|name| !name.trim().is_empty())
                .map_or_else(|| vendor.to_owned(), |name| name.trim().to_owned());
            Some(Adapter {
                name: format!("{name} · renderD{node}"),
                api: "VA-API",
                profiles: vaapi
                    .as_ref()
                    .and_then(|api| api.profiles(&entry.path()).ok()),
            })
        })
        .collect();
    adapters.sort_by(|left, right| left.name.cmp(&right.name));
    adapters.extend(nvdec::scan());
    adapters
}
