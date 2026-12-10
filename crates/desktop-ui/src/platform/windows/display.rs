use anyhow::{Context, Result, ensure};
use std::mem::size_of;
use windows::{
    Devices::Display::Core::{
        DisplayManager, DisplayManagerOptions, DisplayManagerResult, DisplayWireFormatEotf,
        DisplayWireFormatHdrMetadata,
    },
    Win32::{
        Foundation::HWND, Graphics::Gdi::*, UI::WindowsAndMessaging::EDD_GET_DEVICE_INTERFACE_NAME,
    },
    core::PCWSTR,
};

fn output_mode(
    metadata: DisplayWireFormatHdrMetadata,
    eotf: DisplayWireFormatEotf,
    dolby_in_hdr: bool,
) -> Option<&'static str> {
    if metadata == DisplayWireFormatHdrMetadata::DolbyVisionLowLatency {
        Some("Dolby Vision low-latency wire format")
    } else if eotf == DisplayWireFormatEotf::HdrSmpte2084 && dolby_in_hdr {
        Some("active PQ HDR on a display advertising Dolby Vision in HDR mode")
    } else {
        None
    }
}

// The installed SDK defines GET_ADVANCED_COLOR_INFO_2. windows-rs 0.61
// exposes the common packet header but does not project this Windows 11 packet.
#[repr(C)]
#[derive(Default)]
struct AdvancedColorInfo {
    header: windows::Win32::Devices::Display::DISPLAYCONFIG_DEVICE_INFO_HEADER,
    flags: u32,
    color_encoding: u32,
    bits_per_channel: u32,
    active_mode: i32,
}
fn advanced_color(
    target: &windows::Devices::Display::Core::DisplayTarget,
) -> Result<AdvancedColorInfo> {
    use windows::Win32::{Devices::Display::*, Foundation::LUID};
    let adapter = target.Adapter()?.Id()?;
    let mut info = AdvancedColorInfo {
        header: DISPLAYCONFIG_DEVICE_INFO_HEADER {
            r#type: DISPLAYCONFIG_DEVICE_INFO_TYPE(15),
            size: size_of::<AdvancedColorInfo>() as u32,
            adapterId: LUID {
                LowPart: adapter.LowPart,
                HighPart: adapter.HighPart,
            },
            id: target.AdapterRelativeId()?,
        },
        ..Default::default()
    };
    let code = unsafe { DisplayConfigGetDeviceInfo(&mut info.header) };
    ensure!(
        code == 0,
        "Windows could not read HDR settings (error {code})."
    );
    Ok(info)
}
/// Cache the display target, then poll only its inexpensive Windows HDR state.
#[derive(Default)]
pub(super) struct PlaybackHdrDisplay {
    monitor: usize,
    target: Option<windows::Win32::Devices::Display::DISPLAYCONFIG_DEVICE_INFO_HEADER>,
    checked: Option<std::time::Instant>,
    active: bool,
}

impl PlaybackHdrDisplay {
    pub(super) fn hdr_active(&self) -> bool {
        self.active
    }

    pub(super) fn active(&mut self, hwnd: HWND) -> bool {
        let monitor = unsafe { MonitorFromWindow(hwnd, MONITOR_DEFAULTTONULL) }.0 as usize;
        if self.monitor != monitor {
            *self = Self {
                monitor,
                ..Self::default()
            };
        }
        if monitor == 0 || self.checked.is_some_and(|t| t.elapsed().as_secs() < 1) {
            return self.active;
        }
        self.checked = Some(std::time::Instant::now());
        let info = if let Some(header) = self.target {
            let mut info = AdvancedColorInfo {
                header,
                ..Default::default()
            };
            let code = unsafe {
                windows::Win32::Devices::Display::DisplayConfigGetDeviceInfo(&mut info.header)
            };
            (code == 0).then_some(info)
        } else {
            display_path(hwnd)
                .ok()
                .and_then(|p| p.Target().ok())
                .and_then(|t| advanced_color(&t).ok())
        };
        self.target = info.as_ref().map(|i| i.header);
        self.active = info.is_some_and(|i| i.active_mode == 2);
        self.active
    }
}

fn color_settings(info: &AdvancedColorInfo) -> String {
    let user = if info.flags & (1 << 5) != 0 {
        "on"
    } else {
        "off"
    };
    let active = match info.active_mode {
        0 => "SDR",
        1 => "wide color gamut",
        2 => "HDR",
        _ => "unknown",
    };
    format!(
        "Windows HDR preference {user}, active color mode {active}, {} bits per channel.",
        info.bits_per_channel
    )
}

fn display_path(hwnd: HWND) -> Result<windows::Devices::Display::Core::DisplayPath> {
    // Match the actual playback window to its monitor device interface. Mirrored
    // outputs cannot be identified as a single display with this mapping.
    let mut info = MONITORINFOEXW::default();
    info.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
    let mut ids = Vec::new();
    unsafe {
        GetMonitorInfoW(
            MonitorFromWindow(hwnd, MONITOR_DEFAULTTOPRIMARY),
            &mut info.monitorInfo,
        )
        .ok()?;
        for index in 0.. {
            let mut device = DISPLAY_DEVICEW {
                cb: size_of::<DISPLAY_DEVICEW>() as u32,
                ..Default::default()
            };
            if !EnumDisplayDevicesW(
                PCWSTR(info.szDevice.as_ptr()),
                index,
                &mut device,
                EDD_GET_DEVICE_INTERFACE_NAME,
            )
            .as_bool()
            {
                break;
            }
            if device.StateFlags.contains(DISPLAY_DEVICE_ACTIVE) {
                ids.push(PCWSTR(device.DeviceID.as_ptr()).to_string()?);
            }
        }
    }
    ensure!(
        ids.len() == 1,
        "Windows could not identify a single playback display. Use an extended or single display."
    );
    let manager = DisplayManager::Create(DisplayManagerOptions::None)?;
    let snapshot = manager
        .TryReadCurrentStateForAllTargets()
        .context("Reading the active Windows display configuration")?;
    ensure!(
        snapshot.ErrorCode()? == DisplayManagerResult::Success,
        "Windows could not read the current display configuration."
    );
    for view in snapshot.State()?.Views()? {
        for path in view.Paths()? {
            let Ok(monitor) = path.Target().and_then(|t| t.TryGetMonitor()) else {
                continue;
            };
            if !monitor
                .DeviceId()?
                .to_string()
                .eq_ignore_ascii_case(&ids[0])
            {
                continue;
            }
            return Ok(path);
        }
    }
    anyhow::bail!("Windows could not match the playback window to an active display path.")
}

#[derive(Debug)]
pub struct Hdr10Output;

impl std::fmt::Display for Hdr10Output {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("The playback display is using HDR10 without native Dolby Vision.")
    }
}
impl std::error::Error for Hdr10Output {}

fn hdr10_only(
    wire: Option<(DisplayWireFormatHdrMetadata, DisplayWireFormatEotf)>,
    dolby_in_hdr: Option<bool>,
) -> bool {
    matches!(
        wire,
        Some((
            DisplayWireFormatHdrMetadata::Hdr10 | DisplayWireFormatHdrMetadata::Hdr10Plus,
            DisplayWireFormatEotf::HdrSmpte2084
        ))
    ) && dolby_in_hdr == Some(false)
}

pub fn check(hwnd: HWND) -> Result<&'static str> {
    let path = display_path(hwnd)?;
    let target = path.Target()?;
    let monitor = target.TryGetMonitor()?;
    let wire = path.WireFormat()?;
    let mode = wire.HdrMetadata()?;
    // Some monitors explicitly designate active PQ HDR as a special
    // Dolby Vision mode. Windows exposes this for the Dolby decoder.
    let eotf = wire.Eotf()?;
    let support = monitor.IsDolbyVisionSupportedInHdrMode().ok();
    let special = support.unwrap_or(false);
    if let Some(label) = output_mode(mode, eotf, special) {
        return Ok(label);
    }
    let color = advanced_color(&target).ok();
    if let Some(output) = sdr_mode(Some((mode, eotf)), color.as_ref(), special) {
        return Err(output.into());
    }
    if hdr10_only(Some((mode, eotf)), support) {
        return Err(Hdr10Output.into());
    }
    let transfer = match eotf {
        DisplayWireFormatEotf::Sdr => "SDR".to_owned(),
        DisplayWireFormatEotf::HdrSmpte2084 => "PQ HDR".to_owned(),
        other => format!("transfer function {}", other.0),
    };
    let settings = color.as_ref().map(color_settings).unwrap_or_default();
    anyhow::bail!(
        "Windows reports {transfer} and {} for {}. {settings} Dolby Vision in HDR mode support is {special}.",
        match mode {
            DisplayWireFormatHdrMetadata::Hdr10 => "HDR10",
            DisplayWireFormatHdrMetadata::Hdr10Plus => "HDR10+",
            _ => "no Dolby Vision wire metadata",
        },
        monitor.DisplayName()?
    );
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SdrOutput {
    pub hdr_available: bool,
}

impl std::fmt::Display for SdrOutput {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("The playback display is in SDR.")
    }
}
impl std::error::Error for SdrOutput {}

fn sdr_mode(
    wire: Option<(DisplayWireFormatHdrMetadata, DisplayWireFormatEotf)>,
    color: Option<&AdvancedColorInfo>,
    dolby_in_hdr: bool,
) -> Option<SdrOutput> {
    let sdr = match wire {
        Some((DisplayWireFormatHdrMetadata::DolbyVisionLowLatency, _)) => false,
        Some((_, eotf)) => eotf == DisplayWireFormatEotf::Sdr,
        None => color.is_some_and(|info| matches!(info.active_mode, 0 | 1)),
    };
    sdr.then(|| SdrOutput {
        hdr_available: dolby_in_hdr || color.is_some_and(|info| info.hdr_supported()),
    })
}

pub(super) fn playback_output(hwnd: HWND) -> Option<super::PlaybackOutput> {
    let path = display_path(hwnd).ok()?;
    let target = path.Target().ok()?;
    let wire = path
        .WireFormat()
        .and_then(|wire| Ok((wire.HdrMetadata()?, wire.Eotf()?)))
        .ok();
    let color = advanced_color(&target).ok();
    let dolby_in_hdr = target
        .TryGetMonitor()
        .and_then(|m| m.IsDolbyVisionSupportedInHdrMode())
        .ok();
    if hdr10_only(wire, dolby_in_hdr) {
        Some(super::PlaybackOutput::Hdr10)
    } else {
        sdr_mode(wire, color.as_ref(), dolby_in_hdr.unwrap_or(false))
            .map(super::PlaybackOutput::Sdr)
    }
}

impl AdvancedColorInfo {
    fn hdr_supported(&self) -> bool {
        self.flags & (1 << 4) != 0
    }
}

pub struct HdrSettings {
    pub name: String,
    pub bits_per_channel: u32,
    pub enabled: bool,
    pub supported: bool,
    pub description: String,
    header: windows::Win32::Devices::Display::DISPLAYCONFIG_DEVICE_INFO_HEADER,
}
impl HdrSettings {
    pub fn read(hwnd: HWND) -> Result<Self> {
        let target = display_path(hwnd)?.Target()?;
        let info = advanced_color(&target)?;
        Ok(Self {
            name: target.TryGetMonitor()?.DisplayName()?.to_string(),
            bits_per_channel: info.bits_per_channel,
            enabled: info.flags & (1 << 5) != 0,
            supported: info.hdr_supported(),
            description: color_settings(&info),
            header: info.header,
        })
    }
    pub fn set(&self, enabled: bool) -> Result<()> {
        use windows::Win32::Devices::Display::*;
        #[repr(C)]
        struct HdrRequest {
            header: DISPLAYCONFIG_DEVICE_INFO_HEADER,
            enable: u32,
        }
        ensure!(
            self.supported,
            "Windows does not expose HDR controls for {}.",
            self.name
        );
        let request = HdrRequest {
            header: DISPLAYCONFIG_DEVICE_INFO_HEADER {
                r#type: DISPLAYCONFIG_DEVICE_INFO_TYPE(16),
                size: size_of::<HdrRequest>() as u32,
                ..self.header
            },
            enable: u32::from(enabled),
        };
        let code = unsafe { DisplayConfigSetDeviceInfo(&request.header) };
        ensure!(
            code == 0,
            "Windows could not change HDR for {} (error {code}).",
            self.name
        );
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::{
        AdvancedColorInfo, DisplayWireFormatEotf as Eotf, DisplayWireFormatHdrMetadata as Meta,
        SdrOutput, output_mode, sdr_mode,
    };
    #[test]
    fn distinguishes_dolby_in_hdr_from_ordinary_hdr10() {
        let hdr10 = Some((Meta::Hdr10, Eotf::HdrSmpte2084));
        assert!(super::hdr10_only(hdr10, Some(false)));
        assert!(!super::hdr10_only(hdr10, None));
        assert!(!super::hdr10_only(hdr10, Some(true)));
        assert!(!super::hdr10_only(
            Some((Meta::Hdr10, Eotf::Sdr)),
            Some(false)
        ));
        assert!(!super::hdr10_only(
            Some((Meta::DolbyVisionLowLatency, Eotf::HdrSmpte2084)),
            Some(false)
        ));
        assert!(output_mode(Meta::Hdr10, Eotf::HdrSmpte2084, true).is_some());
        assert!(output_mode(Meta::Hdr10, Eotf::HdrSmpte2084, false).is_none());
        assert!(output_mode(Meta::None, Eotf::Sdr, true).is_none());
        assert!(output_mode(Meta::DolbyVisionLowLatency, Eotf::HdrSmpte2084, false).is_some());
    }

    #[test]
    fn distinguishes_sdr_output_from_hdr_support() {
        let color = AdvancedColorInfo {
            flags: 1 << 4,
            ..Default::default()
        };
        assert_eq!(
            sdr_mode(Some((Meta::None, Eotf::Sdr)), Some(&color), false),
            Some(SdrOutput {
                hdr_available: true
            })
        );
        assert_eq!(
            sdr_mode(Some((Meta::None, Eotf::Sdr)), None, false),
            Some(SdrOutput {
                hdr_available: false
            })
        );
        assert!(sdr_mode(Some((Meta::Hdr10, Eotf::HdrSmpte2084)), Some(&color), true).is_none());
        assert!(sdr_mode(Some((Meta::DolbyVisionLowLatency, Eotf::Sdr)), None, true).is_none());
    }
}
