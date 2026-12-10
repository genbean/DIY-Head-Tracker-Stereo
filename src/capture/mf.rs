//! Media Foundation (IMFSourceReader) camera access.
//!
//! COM objects here are not `Send`; create and use a `Camera` on one thread
//! (the capture thread) and ship decoded frames out over a channel.

use super::{FourCC, VideoMode};
use anyhow::{anyhow, bail, Context, Result};
use windows::core::{Interface, GUID, PWSTR};
use windows::Win32::Media::DirectShow::{
    CameraControl_Exposure, CameraControl_Focus, IAMCameraControl, IAMVideoProcAmp, VideoProcAmp_Brightness,
    VideoProcAmp_Contrast, VideoProcAmp_Gain, VideoProcAmp_Gamma, VideoProcAmp_Sharpness,
};
use windows::Win32::Media::MediaFoundation::*;
use windows::Win32::System::Com::{CoInitializeEx, CoTaskMemFree, COINIT_MULTITHREADED};

const STREAM: u32 = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32;

/// Make sure COM + MF are started on this thread. Safe to call repeatedly.
fn ensure_mf() -> Result<()> {
    thread_local! { static INIT: std::cell::Cell<bool> = const { std::cell::Cell::new(false) }; }
    if INIT.with(|c| c.get()) {
        return Ok(());
    }
    unsafe {
        // S_FALSE / RPC_E_CHANGED_MODE are fine: COM is already up on this thread.
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        MFStartup(MF_VERSION, MFSTARTUP_FULL).context("MFStartup")?;
    }
    INIT.with(|c| c.set(true));
    Ok(())
}

#[derive(Clone, Debug)]
pub struct DeviceInfo {
    pub index: usize,
    pub name: String,
    pub symbolic_link: String,
}

fn get_string(attrs: &IMFActivate, key: &GUID) -> Result<String> {
    unsafe {
        let mut p = PWSTR::null();
        let mut len = 0u32;
        attrs.GetAllocatedString(key, &mut p, &mut len)?;
        let s = p.to_string().unwrap_or_default();
        CoTaskMemFree(Some(p.0 as *const _));
        Ok(s)
    }
}

fn enum_activates() -> Result<Vec<IMFActivate>> {
    ensure_mf()?;
    unsafe {
        let mut attrs: Option<IMFAttributes> = None;
        MFCreateAttributes(&mut attrs, 1)?;
        let attrs = attrs.ok_or_else(|| anyhow!("MFCreateAttributes returned null"))?;
        attrs.SetGUID(&MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE, &MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE_VIDCAP_GUID)?;
        let mut pp: *mut Option<IMFActivate> = std::ptr::null_mut();
        let mut count = 0u32;
        MFEnumDeviceSources(&attrs, &mut pp, &mut count)?;
        let mut out = Vec::with_capacity(count as usize);
        if !pp.is_null() {
            let slice = std::slice::from_raw_parts_mut(pp, count as usize);
            for a in slice.iter_mut() {
                if let Some(a) = a.take() {
                    out.push(a);
                }
            }
            CoTaskMemFree(Some(pp as *const _));
        }
        Ok(out)
    }
}

pub fn list_devices() -> Result<Vec<DeviceInfo>> {
    let acts = enum_activates()?;
    Ok(acts
        .iter()
        .enumerate()
        .map(|(i, a)| DeviceInfo {
            index: i,
            name: get_string(a, &MF_DEVSOURCE_ATTRIBUTE_FRIENDLY_NAME).unwrap_or_else(|_| "<unnamed>".into()),
            symbolic_link: get_string(a, &MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE_VIDCAP_SYMBOLIC_LINK).unwrap_or_default(),
        })
        .collect())
}

/// A frame as delivered by MF, before decoding.
pub struct RawFrame {
    pub data: Vec<u8>,
    /// Sample presentation time, 100 ns units.
    pub sample_time: i64,
    /// QPC-based system time (100 ns) at which the driver stamped the frame, if provided.
    pub device_system_time: Option<u64>,
    /// MFGetSystemTime() (100 ns, QPC based) when ReadSample returned.
    pub received_system_time: i64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CameraControl {
    Exposure,
    Focus,
    Gain,
    Brightness,
    Contrast,
    Gamma,
    Sharpness,
}

impl CameraControl {
    pub const ALL: [CameraControl; 7] = [
        CameraControl::Exposure,
        CameraControl::Gain,
        CameraControl::Brightness,
        CameraControl::Contrast,
        CameraControl::Gamma,
        CameraControl::Sharpness,
        CameraControl::Focus,
    ];
}

#[derive(Clone, Copy, Debug)]
pub struct ControlRange {
    pub min: i32,
    pub max: i32,
    pub step: i32,
    pub default: i32,
    pub current: i32,
    /// 1 = auto, 2 = manual (KSPROPERTY flags)
    pub caps_flags: i32,
    pub current_flags: i32,
}

pub struct Camera {
    source: IMFMediaSource,
    reader: IMFSourceReader,
    modes: Vec<VideoMode>,
    current: Option<VideoMode>,
    pub info: DeviceInfo,
}

fn unpack(v: u64) -> (u32, u32) {
    ((v >> 32) as u32, (v & 0xFFFF_FFFF) as u32)
}

fn mode_from_type(index: u32, mt: &IMFMediaType) -> Result<VideoMode> {
    unsafe {
        let sub = mt.GetGUID(&MF_MT_SUBTYPE)?;
        let (width, height) = unpack(mt.GetUINT64(&MF_MT_FRAME_SIZE)?);
        let (fps_num, fps_den) = mt.GetUINT64(&MF_MT_FRAME_RATE).map(unpack).unwrap_or((0, 1));
        Ok(VideoMode { index, format: FourCC(sub.data1), width, height, fps_num, fps_den })
    }
}

impl Camera {
    pub fn open(device_index: usize) -> Result<Camera> {
        let acts = enum_activates()?;
        let act = acts.get(device_index).ok_or_else(|| anyhow!("no camera at index {device_index}"))?;
        let info = DeviceInfo {
            index: device_index,
            name: get_string(act, &MF_DEVSOURCE_ATTRIBUTE_FRIENDLY_NAME).unwrap_or_default(),
            symbolic_link: get_string(act, &MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE_VIDCAP_SYMBOLIC_LINK).unwrap_or_default(),
        };
        unsafe {
            let source: IMFMediaSource = act.ActivateObject().context("ActivateObject")?;
            let mut attrs: Option<IMFAttributes> = None;
            MFCreateAttributes(&mut attrs, 4)?;
            let attrs = attrs.unwrap();
            // Deliver frames as soon as they arrive; no internal queuing.
            attrs.SetUINT32(&MF_LOW_LATENCY, 1)?;
            // We decode ourselves; never let MF insert a colour converter.
            attrs.SetUINT32(&MF_READWRITE_DISABLE_CONVERTERS, 1)?;
            let reader = MFCreateSourceReaderFromMediaSource(&source, &attrs).context("CreateSourceReader")?;
            let mut modes = Vec::new();
            let mut i = 0u32;
            loop {
                match reader.GetNativeMediaType(STREAM, i) {
                    Ok(mt) => {
                        if let Ok(m) = mode_from_type(i, &mt) {
                            modes.push(m);
                        }
                        i += 1;
                    }
                    Err(e) if e.code() == MF_E_NO_MORE_TYPES => break,
                    Err(e) => return Err(e).context("GetNativeMediaType"),
                }
            }
            Ok(Camera { source, reader, modes, current: None, info })
        }
    }

    pub fn modes(&self) -> &[VideoMode] {
        &self.modes
    }

    pub fn current_mode(&self) -> Option<&VideoMode> {
        self.current.as_ref()
    }

    pub fn set_mode(&mut self, mode_index: u32) -> Result<()> {
        unsafe {
            let mt = self.reader.GetNativeMediaType(STREAM, mode_index)?;
            self.reader.SetCurrentMediaType(STREAM, None, &mt).context("SetCurrentMediaType")?;
            self.reader.SetStreamSelection(STREAM, true)?;
            let cur = self.reader.GetCurrentMediaType(STREAM)?;
            self.current = Some(mode_from_type(mode_index, &cur)?);
        }
        Ok(())
    }

    /// Blocking read of the next frame. Returns Ok(None) on a stream tick / gap.
    pub fn read(&mut self) -> Result<Option<RawFrame>> {
        unsafe {
            let mut actual = 0u32;
            let mut flags = 0u32;
            let mut ts = 0i64;
            let mut sample: Option<IMFSample> = None;
            self.reader
                .ReadSample(STREAM, 0, Some(&mut actual), Some(&mut flags), Some(&mut ts), Some(&mut sample))
                .context("ReadSample")?;
            let received_system_time = MFGetSystemTime();
            if flags & MF_SOURCE_READERF_ENDOFSTREAM.0 as u32 != 0 {
                bail!("end of stream");
            }
            if flags & MF_SOURCE_READERF_ERROR.0 as u32 != 0 {
                bail!("source reader error flag");
            }
            let Some(sample) = sample else { return Ok(None) };
            let device_system_time = sample.GetUINT64(&MFSampleExtension_DeviceReferenceSystemTime).ok();
            let buf = sample.ConvertToContiguousBuffer()?;
            let mut p: *mut u8 = std::ptr::null_mut();
            let mut len = 0u32;
            buf.Lock(&mut p, None, Some(&mut len))?;
            let data = std::slice::from_raw_parts(p, len as usize).to_vec();
            buf.Unlock()?;
            Ok(Some(RawFrame { data, sample_time: ts, device_system_time, received_system_time }))
        }
    }

    fn cam_ctl(&self) -> Option<IAMCameraControl> {
        self.source.cast().ok()
    }
    fn proc_amp(&self) -> Option<IAMVideoProcAmp> {
        self.source.cast().ok()
    }

    pub fn control_range(&self, c: CameraControl) -> Option<ControlRange> {
        unsafe {
            let (mut min, mut max, mut step, mut def, mut caps, mut cur, mut curf) = (0, 0, 0, 0, 0, 0, 0);
            match c {
                CameraControl::Exposure | CameraControl::Focus => {
                    let cc = self.cam_ctl()?;
                    let p = if c == CameraControl::Exposure { CameraControl_Exposure } else { CameraControl_Focus };
                    cc.GetRange(p.0, &mut min, &mut max, &mut step, &mut def, &mut caps).ok()?;
                    cc.Get(p.0, &mut cur, &mut curf).ok()?;
                }
                _ => {
                    let pa = self.proc_amp()?;
                    let p = match c {
                        CameraControl::Gain => VideoProcAmp_Gain,
                        CameraControl::Brightness => VideoProcAmp_Brightness,
                        CameraControl::Contrast => VideoProcAmp_Contrast,
                        CameraControl::Gamma => VideoProcAmp_Gamma,
                        _ => VideoProcAmp_Sharpness,
                    };
                    pa.GetRange(p.0, &mut min, &mut max, &mut step, &mut def, &mut caps).ok()?;
                    pa.Get(p.0, &mut cur, &mut curf).ok()?;
                }
            }
            Some(ControlRange { min, max, step, default: def, current: cur, caps_flags: caps, current_flags: curf })
        }
    }

    /// Set a control. `auto` selects the camera's automatic mode where supported.
    pub fn set_control(&self, c: CameraControl, value: i32, auto: bool) -> Result<()> {
        let flags = if auto { 1 } else { 2 };
        unsafe {
            match c {
                CameraControl::Exposure | CameraControl::Focus => {
                    let cc = self.cam_ctl().ok_or_else(|| anyhow!("no IAMCameraControl"))?;
                    let p = if c == CameraControl::Exposure { CameraControl_Exposure } else { CameraControl_Focus };
                    cc.Set(p.0, value, flags)?;
                }
                _ => {
                    let pa = self.proc_amp().ok_or_else(|| anyhow!("no IAMVideoProcAmp"))?;
                    let p = match c {
                        CameraControl::Gain => VideoProcAmp_Gain,
                        CameraControl::Brightness => VideoProcAmp_Brightness,
                        CameraControl::Contrast => VideoProcAmp_Contrast,
                        CameraControl::Gamma => VideoProcAmp_Gamma,
                        _ => VideoProcAmp_Sharpness,
                    };
                    pa.Set(p.0, value, flags)?;
                }
            }
        }
        Ok(())
    }
}

impl Drop for Camera {
    fn drop(&mut self) {
        unsafe {
            let _ = self.source.Shutdown();
        }
    }
}

/// Current MF system time (100 ns, QPC based) — same clock as `RawFrame` timestamps.
pub fn system_time_100ns() -> i64 {
    unsafe { MFGetSystemTime() }
}
