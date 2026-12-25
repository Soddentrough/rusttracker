use super::*;
use crate::state::AppState;
use anyhow::Result;
use crossbeam_channel::{Receiver, Sender, bounded};
use std::sync::{Arc, Mutex};

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub(super) fn run_wasapi_exclusive_multichannel(
    selected_device_name: Option<&str>,
    audio_source_opt: &mut Option<Box<dyn AudioSource>>,
    shared_state: Arc<Mutex<AppState>>,
    target_rate: u32,
    _target_channels: u16,
    _surround_upmix_enabled: bool,
    mpegh_bitstream: bool,
    allow_exclusive: bool,
    file_path: &str,
) -> Result<PlaybackHandle> {
    use windows::Win32::Foundation::{CloseHandle, HANDLE, PROPERTYKEY};
    use windows::Win32::Media::Audio::*;
    use windows::Win32::System::Com::*;
    use windows::Win32::System::Threading::{
        CreateEventW, GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_TIME_CRITICAL,
        WaitForSingleObject,
    };
    use windows::Win32::System::Variant::VT_LPWSTR;
    use windows::core::{GUID, Interface};

    struct ComGuard(bool);
    impl ComGuard {
        fn init_multithreaded() -> Self {
            let hr = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
            Self(hr.is_ok())
        }
    }
    impl Drop for ComGuard {
        fn drop(&mut self) {
            if self.0 {
                unsafe {
                    CoUninitialize();
                }
            }
        }
    }

    struct OwnedHandle(HANDLE);
    impl OwnedHandle {
        fn new(handle: HANDLE) -> Self {
            Self(handle)
        }
        fn as_raw(&self) -> HANDLE {
            self.0
        }
        fn into_raw(mut self) -> HANDLE {
            let h = self.0;
            self.0 = HANDLE::default();
            h
        }
        fn reset(&mut self, handle: HANDLE) {
            if !self.0.is_invalid() {
                unsafe {
                    let _ = CloseHandle(self.0);
                }
            }
            self.0 = handle;
        }
        fn clear(&mut self) {
            self.reset(HANDLE::default());
        }
    }
    impl Drop for OwnedHandle {
        fn drop(&mut self) {
            self.clear();
        }
    }

    struct CoTaskMemPwstr(windows::core::PWSTR);
    impl CoTaskMemPwstr {
        fn to_string_lossy(&self) -> Option<String> {
            if self.0.is_null() {
                None
            } else {
                unsafe { self.0.to_string().ok() }
            }
        }
    }
    impl Drop for CoTaskMemPwstr {
        fn drop(&mut self) {
            if !self.0.is_null() {
                unsafe {
                    CoTaskMemFree(Some(self.0.0 as *const std::ffi::c_void));
                }
            }
        }
    }

    struct CoTaskMemWaveFormat(*mut WAVEFORMATEX);
    impl Drop for CoTaskMemWaveFormat {
        fn drop(&mut self) {
            if !self.0.is_null() {
                unsafe {
                    CoTaskMemFree(Some(self.0 as *const std::ffi::c_void));
                }
            }
        }
    }

    fn get_wasapi_device_id(device: &IMMDevice) -> String {
        unsafe {
            device
                .GetId()
                .ok()
                .map(CoTaskMemPwstr)
                .and_then(|s| s.to_string_lossy())
                .unwrap_or_default()
        }
    }

    /// Returns `Some(pid)` if another process currently has an active audio session
    /// (`AudioSessionStateActive`) on `device`.
    fn device_has_other_active_audio_session(device: &IMMDevice) -> Option<u32> {
        let self_pid = std::process::id();
        unsafe {
            let mgr: IAudioSessionManager2 = device.Activate(CLSCTX_ALL, None).ok()?;
            let enumerator = mgr.GetSessionEnumerator().ok()?;
            let count = enumerator.GetCount().ok()?;
            for i in 0..count {
                let Ok(ctrl) = enumerator.GetSession(i) else {
                    continue;
                };
                let Ok(state) = ctrl.GetState() else {
                    continue;
                };
                if state != AudioSessionStateActive {
                    continue;
                }
                let Ok(ctrl2) = ctrl.cast::<IAudioSessionControl2>() else {
                    continue;
                };
                let Ok(pid) = ctrl2.GetProcessId() else {
                    continue;
                };
                if pid != 0 && pid != self_pid {
                    return Some(pid);
                }
            }
            None
        }
    }

    const WAIT_OBJECT_0: u32 = 0;
    const KSDATAFORMAT_SUBTYPE_PCM: GUID = GUID {
        data1: 0x00000001,
        data2: 0x0000,
        data3: 0x0010,
        data4: [0x80, 0x00, 0x00, 0xaa, 0x00, 0x38, 0x9b, 0x71],
    };
    const KSDATAFORMAT_SUBTYPE_IEEE_FLOAT: GUID = GUID {
        data1: 0x00000003,
        data2: 0x0000,
        data3: 0x0010,
        data4: [0x80, 0x00, 0x00, 0xaa, 0x00, 0x38, 0x9b, 0x71],
    };
    const PKEY_DEVICE_FRIENDLY_NAME: PROPERTYKEY = PROPERTYKEY {
        fmtid: GUID::from_u128(0xa45c254e_df1c_4efd_8020_67d146a850e0),
        pid: 14,
    };

    #[derive(Clone, Copy, Debug)]
    enum WasapiPcmFormat {
        I24In32,
        F32,
        I32,
        I16,
    }

    impl WasapiPcmFormat {
        fn container_bits(self) -> u16 {
            match self {
                Self::I24In32 | Self::F32 | Self::I32 => 32,
                Self::I16 => 16,
            }
        }
        fn valid_bits(self) -> u16 {
            match self {
                Self::I24In32 => 24,
                Self::F32 | Self::I32 => 32,
                Self::I16 => 16,
            }
        }
        fn sub_format(self) -> GUID {
            match self {
                Self::F32 => KSDATAFORMAT_SUBTYPE_IEEE_FLOAT,
                Self::I24In32 | Self::I32 | Self::I16 => KSDATAFORMAT_SUBTYPE_PCM,
            }
        }
        fn bytes_per_sample(self) -> usize {
            (self.container_bits() / 8) as usize
        }
        fn label(self) -> &'static str {
            match self {
                Self::I24In32 => "24-bit PCM (in 32-bit container)",
                Self::F32 => "32-bit IEEE Float",
                Self::I32 => "32-bit PCM",
                Self::I16 => "16-bit PCM",
            }
        }
    }

    fn build_wave_format(
        channels: u16,
        rate: u32,
        channel_mask: u32,
        fmt: WasapiPcmFormat,
    ) -> WAVEFORMATEXTENSIBLE {
        let container_bits = fmt.container_bits();
        let block_align = channels * (container_bits / 8);
        let avg_bytes = rate * block_align as u32;
        WAVEFORMATEXTENSIBLE {
            Format: WAVEFORMATEX {
                wFormatTag: 0xFFFE,
                nChannels: channels,
                nSamplesPerSec: rate,
                nAvgBytesPerSec: avg_bytes,
                nBlockAlign: block_align,
                wBitsPerSample: container_bits,
                cbSize: 22,
            },
            Samples: WAVEFORMATEXTENSIBLE_0 {
                wValidBitsPerSample: fmt.valid_bits(),
            },
            dwChannelMask: channel_mask,
            SubFormat: fmt.sub_format(),
        }
    }

    fn get_wasapi_device_name(device: &IMMDevice) -> Option<String> {
        unsafe {
            let store = device.OpenPropertyStore(STGM_READ).ok()?;
            let propvar = store.GetValue(&PKEY_DEVICE_FRIENDLY_NAME).ok()?;
            if propvar.Anonymous.Anonymous.vt == VT_LPWSTR {
                let pwstr = propvar.Anonymous.Anonymous.Anonymous.pwszVal;
                if !pwstr.is_null() {
                    pwstr.to_string().ok()
                } else {
                    None
                }
            } else {
                let s = propvar.to_string();
                if s.is_empty() { None } else { Some(s) }
            }
        }
    }

    fn try_open_exclusive_client(
        device: &IMMDevice,
        channels: u16,
        rate: u32,
        channel_mask: u32,
        fmt: WasapiPcmFormat,
    ) -> Result<(IAudioClient, IAudioRenderClient, HANDLE, u32)> {
        const AUDCLNT_E_BUFFER_SIZE_NOT_ALIGNED_HR: i32 = -2004287463i32; // 0x88890019

        let wf = build_wave_format(channels, rate, channel_mask, fmt);
        let wf_ptr = &wf as *const WAVEFORMATEXTENSIBLE as *const WAVEFORMATEX;

        let audio_client: IAudioClient = unsafe { device.Activate(CLSCTX_ALL, None)? };
        if unsafe { audio_client.IsFormatSupported(AUDCLNT_SHAREMODE_EXCLUSIVE, wf_ptr, None) }
            != windows::core::HRESULT(0)
        {
            return Err(anyhow::anyhow!(
                "Format unsupported: {}ch @ {} Hz ({})",
                channels,
                rate,
                fmt.label()
            ));
        }

        let mut default_period = 0i64;
        let mut min_period = 0i64;
        unsafe {
            let _ = audio_client.GetDevicePeriod(Some(&mut default_period), Some(&mut min_period));
        }
        let mut buffer_duration = if default_period > 0 {
            default_period.max(200_000)
        } else if min_period > 0 {
            min_period.max(200_000)
        } else {
            200_000
        };

        let init_res = unsafe {
            audio_client.Initialize(
                AUDCLNT_SHAREMODE_EXCLUSIVE,
                AUDCLNT_STREAMFLAGS_EVENTCALLBACK,
                buffer_duration,
                buffer_duration,
                wf_ptr,
                None,
            )
        };

        let active_client = match init_res {
            Ok(()) => audio_client,
            Err(e) if e.code().0 == AUDCLNT_E_BUFFER_SIZE_NOT_ALIGNED_HR => {
                let aligned_frames = unsafe { audio_client.GetBufferSize()? };
                buffer_duration =
                    ((10_000_000.0 * aligned_frames as f64 / rate as f64) + 0.5) as i64;
                drop(audio_client);
                let retry_client: IAudioClient = unsafe { device.Activate(CLSCTX_ALL, None)? };
                unsafe {
                    retry_client
                        .Initialize(
                            AUDCLNT_SHAREMODE_EXCLUSIVE,
                            AUDCLNT_STREAMFLAGS_EVENTCALLBACK,
                            buffer_duration,
                            buffer_duration,
                            wf_ptr,
                            None,
                        )
                        .map_err(|e| anyhow::anyhow!(e))?;
                }
                retry_client
            }
            Err(e) => return Err(anyhow::anyhow!(e)),
        };

        let event = OwnedHandle::new(unsafe { CreateEventW(None, false, false, None)? });
        unsafe {
            active_client
                .SetEventHandle(event.as_raw())
                .map_err(|e| anyhow::anyhow!(e))?;
        }
        let buffer_frames = unsafe { active_client.GetBufferSize()? };
        let render_client: IAudioRenderClient =
            unsafe { active_client.GetService().map_err(|e| anyhow::anyhow!(e))? };
        Ok((
            active_client,
            render_client,
            event.into_raw(),
            buffer_frames,
        ))
    }

    /// Negotiate a WASAPI Exclusive Mode IEC 61937-13 bitstream carrier for 12-channel (`7.1.4` / `11.1`)
    /// MPEG-H 3D Audio (`CICP Layout 19`) to an HDMI AVR (such as the Denon AVR-X3800H).
    ///
    /// First probes dedicated MPEG-H IEC 61937 subtype GUIDs (`00000019-0cea-...` and `0000000f-0cea-...`).
    /// When the endpoint is a multichannel HDMI AVR (or the user explicitly enabled MPEG-H 11.1) and the
    /// Windows GPU HDMI driver only registers legacy CEA-861-D/E IEC 61937 subtypes in `IsFormatSupported`,
    /// also probes high-bitrate 192 kHz IEC 61937 carriers (`E-AC-3` 2ch @ 192 kHz = 6.144 Mbps `rate_factor = 4`,
    /// `DTS-HD` / `MLP` 8ch @ 192 kHz = 24.576 Mbps `rate_factor = 16`), because the AVR decodes the stream
    /// from the embedded IEC 61937-13 `Pa/Pb/Pc` burst preamble (`Pc = 0x0019`).
    fn try_open_exclusive_mpegh_iec61937_client(
        device: &IMMDevice,
        allow_cea_carrier_fallback: bool,
    ) -> Result<(IAudioClient, IAudioRenderClient, HANDLE, u32, usize, String)> {
        const AUDCLNT_E_BUFFER_SIZE_NOT_ALIGNED_HR: i32 = -2004287463i32; // 0x88890019

        // CEA-861.3 / IEC 61937-13 MPEG-H 3D Audio and compatible 192 kHz HDMI IEC 61937 carriers:
        // (guid_data1, channels, rate_hz, channel_mask, rate_factor, carrier_label, requires_avr_fallback)
        let candidates: &[(u32, u16, u32, u32, usize, &str, bool)] = &[
            (
                0x00000019,
                2,
                192_000,
                0x3,
                4,
                "IEC 61937-13 MPEG-H (2ch @ 192 kHz)",
                false,
            ),
            (
                0x0000000f,
                2,
                192_000,
                0x3,
                4,
                "CEA-861-G MPEG-H 3D Audio (2ch @ 192 kHz)",
                false,
            ),
            (
                0x00000019,
                8,
                192_000,
                0x63F,
                16,
                "IEC 61937-13 MPEG-H HBR (8ch @ 192 kHz)",
                false,
            ),
            (
                0x0000000f,
                8,
                192_000,
                0x63F,
                16,
                "CEA-861-G MPEG-H 3D Audio HBR (8ch @ 192 kHz)",
                false,
            ),
            (
                0x0000000a,
                2,
                192_000,
                0x3,
                4,
                "IEC 61937-13 over HDMI 192 kHz 2ch carrier",
                true,
            ),
            (
                0x0000000b,
                8,
                192_000,
                0x63F,
                16,
                "IEC 61937-13 over HDMI 192 kHz 8ch HBR carrier",
                true,
            ),
            (
                0x0000000c,
                8,
                192_000,
                0x63F,
                16,
                "IEC 61937-13 over HDMI 192 kHz 8ch MAT/MLP carrier",
                true,
            ),
        ];

        #[repr(C, packed)]
        struct WaveFormatExtensibleIec61937 {
            format_ext: WAVEFORMATEXTENSIBLE,
            dw_encoded_samples_per_sec: u32,
            dw_encoded_channel_count: u32,
            dw_average_bytes_per_sec: u32,
        }

        let mut last_err = anyhow::anyhow!("No IEC 61937-13 MPEG-H carrier supported on endpoint");

        for &(
            guid_data1,
            carrier_ch,
            carrier_rate,
            carrier_mask,
            rate_factor,
            label,
            needs_fallback,
        ) in candidates
        {
            if needs_fallback && !allow_cea_carrier_fallback {
                continue;
            }
            let sub_format = GUID {
                data1: guid_data1,
                data2: 0x0cea,
                data3: 0x0010,
                data4: [0x80, 0x00, 0x00, 0xaa, 0x00, 0x38, 0x9b, 0x71],
            };
            let block_align = carrier_ch * 2; // 16-bit IEC 61937 words
            let avg_bytes = carrier_rate * block_align as u32;

            // Try both WAVEFORMATEXTENSIBLE_IEC61937 (cbSize = 34, standard for >48 kHz HDMI IEC 61937)
            // and legacy WAVEFORMATEXTENSIBLE (cbSize = 22).
            for &use_iec_ext in &[true, false] {
                let wf_ext = WAVEFORMATEXTENSIBLE {
                    Format: WAVEFORMATEX {
                        wFormatTag: 0xFFFE,
                        nChannels: carrier_ch,
                        nSamplesPerSec: carrier_rate,
                        nAvgBytesPerSec: avg_bytes,
                        nBlockAlign: block_align,
                        wBitsPerSample: 16,
                        cbSize: if use_iec_ext { 34 } else { 22 },
                    },
                    Samples: WAVEFORMATEXTENSIBLE_0 {
                        wValidBitsPerSample: 16,
                    },
                    dwChannelMask: carrier_mask,
                    SubFormat: sub_format,
                };
                let wf_iec = WaveFormatExtensibleIec61937 {
                    format_ext: wf_ext,
                    dw_encoded_samples_per_sec: carrier_rate,
                    dw_encoded_channel_count: carrier_ch as u32,
                    dw_average_bytes_per_sec: avg_bytes,
                };
                let wf_ptr = if use_iec_ext {
                    &wf_iec as *const WaveFormatExtensibleIec61937 as *const WAVEFORMATEX
                } else {
                    &wf_ext as *const WAVEFORMATEXTENSIBLE as *const WAVEFORMATEX
                };

                let audio_client: IAudioClient = match unsafe { device.Activate(CLSCTX_ALL, None) }
                {
                    Ok(c) => c,
                    Err(e) => {
                        last_err = anyhow::anyhow!(e);
                        continue;
                    }
                };
                if unsafe {
                    audio_client.IsFormatSupported(AUDCLNT_SHAREMODE_EXCLUSIVE, wf_ptr, None)
                } != windows::core::HRESULT(0)
                {
                    continue;
                }

                let mut default_period = 0i64;
                let mut min_period = 0i64;
                unsafe {
                    let _ = audio_client
                        .GetDevicePeriod(Some(&mut default_period), Some(&mut min_period));
                }
                let mut buffer_duration = if min_period > 0 {
                    min_period
                } else if default_period > 0 {
                    default_period.max(100_000)
                } else {
                    100_000
                };

                let init_res = unsafe {
                    audio_client.Initialize(
                        AUDCLNT_SHAREMODE_EXCLUSIVE,
                        AUDCLNT_STREAMFLAGS_EVENTCALLBACK,
                        buffer_duration,
                        buffer_duration,
                        wf_ptr,
                        None,
                    )
                };

                let active_client = match init_res {
                    Ok(()) => audio_client,
                    Err(e)
                        if e.code().0 == AUDCLNT_E_BUFFER_SIZE_NOT_ALIGNED_HR
                            || e.code() == windows::core::HRESULT(0x80070057u32 as i32) =>
                    {
                        let aligned_frames = match unsafe { audio_client.GetBufferSize() } {
                            Ok(f) if f > 0 => f,
                            _ => {
                                last_err = anyhow::anyhow!(e);
                                continue;
                            }
                        };
                        buffer_duration = ((10_000_000.0 * aligned_frames as f64
                            / carrier_rate as f64)
                            + 0.5) as i64;
                        drop(audio_client);
                        let retry_client: IAudioClient =
                            match unsafe { device.Activate(CLSCTX_ALL, None) } {
                                Ok(c) => c,
                                Err(e2) => {
                                    last_err = anyhow::anyhow!(e2);
                                    continue;
                                }
                            };
                        if let Err(e2) = unsafe {
                            retry_client.Initialize(
                                AUDCLNT_SHAREMODE_EXCLUSIVE,
                                AUDCLNT_STREAMFLAGS_EVENTCALLBACK,
                                buffer_duration,
                                buffer_duration,
                                wf_ptr,
                                None,
                            )
                        } {
                            last_err = anyhow::anyhow!(e2);
                            continue;
                        }
                        retry_client
                    }
                    Err(e) => {
                        last_err = anyhow::anyhow!(e);
                        continue;
                    }
                };

                let event =
                    OwnedHandle::new(match unsafe { CreateEventW(None, false, false, None) } {
                        Ok(ev) => ev,
                        Err(e) => {
                            last_err = anyhow::anyhow!(e);
                            continue;
                        }
                    });
                if let Err(e) = unsafe { active_client.SetEventHandle(event.as_raw()) } {
                    last_err = anyhow::anyhow!(e);
                    continue;
                }
                let buffer_frames = match unsafe { active_client.GetBufferSize() } {
                    Ok(f) => f,
                    Err(e) => {
                        last_err = anyhow::anyhow!(e);
                        continue;
                    }
                };
                let render_client: IAudioRenderClient = match unsafe { active_client.GetService() }
                {
                    Ok(rc) => rc,
                    Err(e) => {
                        last_err = anyhow::anyhow!(e);
                        continue;
                    }
                };

                return Ok((
                    active_client,
                    render_client,
                    event.into_raw(),
                    buffer_frames,
                    rate_factor,
                    label.to_string(),
                ));
            }
        }

        Err(last_err)
    }

    const SPATIAL_714_STATIC_OBJECT_TYPES: [AudioObjectType; 12] = [
        AudioObjectType_FrontLeft,
        AudioObjectType_FrontRight,
        AudioObjectType_FrontCenter,
        AudioObjectType_LowFrequency,
        AudioObjectType_SideLeft,
        AudioObjectType_SideRight,
        AudioObjectType_BackLeft,
        AudioObjectType_BackRight,
        AudioObjectType_TopFrontLeft,
        AudioObjectType_TopFrontRight,
        AudioObjectType_TopBackLeft,
        AudioObjectType_TopBackRight,
    ];

    // Field declaration order is load-bearing for COM teardown: child `ISpatialAudioObject`
    // instances must be released before `stream`, `_fmt_enum`, and `_spatial_client`.
    struct SpatialAudio714State {
        objects: Vec<ISpatialAudioObject>,
        stream: ISpatialAudioObjectRenderStream,
        _fmt_enum: IAudioFormatEnumerator,
        _spatial_client: ISpatialAudioClient,
        carrier_label: String,
    }

    impl SpatialAudio714State {
        fn activate_static_objects(&mut self) -> Result<()> {
            self.objects.clear();
            if self.objects.capacity() < SPATIAL_714_STATIC_OBJECT_TYPES.len() {
                self.objects
                    .reserve(SPATIAL_714_STATIC_OBJECT_TYPES.len() - self.objects.capacity());
            }
            for obj_type in SPATIAL_714_STATIC_OBJECT_TYPES {
                let obj =
                    unsafe { self.stream.ActivateSpatialAudioObject(obj_type) }.map_err(|e| {
                        anyhow::anyhow!("ActivateSpatialAudioObject({:?}) failed: {}", obj_type, e)
                    })?;
                self.objects.push(obj);
            }
            Ok(())
        }
    }

    /// Opens a 12-channel (`7.1.4` / `11.1`) Windows Spatial Audio (`ISpatialAudioClient` ->
    /// `ISpatialAudioObjectRenderStream`) stream with all 12 static 7.1.4 bed objects
    /// (`FL, FR, FC, LFE, SL, SR, BL, BR, TFL, TFR, TBL, TBR`).
    ///
    /// When "Dolby Atmos for Home Theater" (`DolbyMatEnc.dll`) is active on the endpoint
    /// (`GetMaxDynamicObjectCount() > 0`), Windows Spatial Audio encodes all 12 static bed objects
    /// into Dolby MAT 2.0 over HDMI/eARC so the AVR (e.g. Denon AVR-X3800H via LG OLED C4 eARC)
    /// receives discrete 7.1.4 (11.1) with height channels. If Windows Spatial Sound is Off
    /// (`GetMaxDynamicObjectCount() == 0`) and the Shared Mode `MixFormat` has `< 12` channels,
    /// `AudioDg.exe` would fold the 12 objects down to 2ch Stereo, so we decline and let WASAPI
    /// Exclusive 8ch (7.1) LPCM take over instead.
    fn try_open_spatial_audio_714_client(
        device: &IMMDevice,
        mix_channels: u16,
    ) -> Result<(SpatialAudio714State, HANDLE, u32, u32)> {
        use windows::Win32::System::Com::StructuredStorage::PROPVARIANT;
        use windows::Win32::System::Variant::VT_BLOB;
        use windows::core::Interface;

        let sac: ISpatialAudioClient = unsafe {
            device
                .Activate(CLSCTX_ALL, None)
                .map_err(|e| anyhow::anyhow!(e))?
        };
        let max_dyn = unsafe { sac.GetMaxDynamicObjectCount().unwrap_or(0) };
        if max_dyn == 0 && mix_channels < 12 {
            return Err(anyhow::anyhow!(
                "Windows Spatial Sound ('Dolby Atmos for Home Theater') is Off on endpoint (GetMaxDynamicObjectCount == 0, MixFormat == {}ch); declining ISpatialAudioClient to avoid stereo folddown",
                mix_channels
            ));
        }

        if let Err(e) = unsafe {
            sac.IsSpatialAudioStreamAvailable(&ISpatialAudioObjectRenderStream::IID, None)
        } {
            return Err(anyhow::anyhow!(
                "ISpatialAudioObjectRenderStream not available on endpoint: {}",
                e
            ));
        }

        let fmt_enum = unsafe {
            sac.GetSupportedAudioObjectFormatEnumerator()
                .map_err(|e| anyhow::anyhow!(e))?
        };
        let fmt_count = unsafe { fmt_enum.GetCount().unwrap_or(0) };
        if fmt_count == 0 {
            return Err(anyhow::anyhow!(
                "ISpatialAudioClient reported 0 supported AudioObject formats"
            ));
        }

        // Prefer 48000 Hz 32-bit float mono object format.
        let mut chosen_wf_ptr: *const WAVEFORMATEX = std::ptr::null();
        let mut chosen_rate = 48000u32;
        for idx in 0..fmt_count {
            if let Ok(wf_ptr) = unsafe { fmt_enum.GetFormat(idx) }
                && !wf_ptr.is_null()
            {
                let wf = unsafe { *wf_ptr };
                if wf.wBitsPerSample == 32 && wf.nChannels == 1 {
                    chosen_wf_ptr = wf_ptr;
                    chosen_rate = wf.nSamplesPerSec;
                    if wf.nSamplesPerSec == 48000 {
                        break;
                    }
                }
            }
        }
        if chosen_wf_ptr.is_null() {
            return Err(anyhow::anyhow!(
                "No 32-bit float mono AudioObject format found in ISpatialAudioClient"
            ));
        }

        let max_frames = unsafe {
            sac.GetMaxFrameCount(chosen_wf_ptr)
                .map_err(|e| anyhow::anyhow!(e))?
        };
        let event = OwnedHandle::new(unsafe {
            CreateEventW(None, false, false, None).map_err(|e| anyhow::anyhow!(e))?
        });

        let mask_714 = AudioObjectType_FrontLeft
            | AudioObjectType_FrontRight
            | AudioObjectType_FrontCenter
            | AudioObjectType_LowFrequency
            | AudioObjectType_SideLeft
            | AudioObjectType_SideRight
            | AudioObjectType_BackLeft
            | AudioObjectType_BackRight
            | AudioObjectType_TopFrontLeft
            | AudioObjectType_TopFrontRight
            | AudioObjectType_TopBackLeft
            | AudioObjectType_TopBackRight;

        let mut params = SpatialAudioObjectRenderStreamActivationParams {
            ObjectFormat: chosen_wf_ptr,
            StaticObjectTypeMask: mask_714,
            MinDynamicObjectCount: 0,
            MaxDynamicObjectCount: 0,
            Category: AudioCategory_Media,
            EventHandle: event.as_raw(),
            NotifyObject: std::mem::ManuallyDrop::new(None),
        };
        let mut pv = std::mem::ManuallyDrop::new(PROPVARIANT::default());
        unsafe {
            (*pv.Anonymous.Anonymous).vt = VT_BLOB;
            (*pv.Anonymous.Anonymous).Anonymous.blob = BLOB {
                cbSize: std::mem::size_of::<SpatialAudioObjectRenderStreamActivationParams>()
                    as u32,
                pBlobData: &mut params as *mut _ as *mut u8,
            };
        }

        let stream: ISpatialAudioObjectRenderStream =
            unsafe { sac.ActivateSpatialAudioStream(&*pv) }
                .map_err(|e| anyhow::anyhow!("ActivateSpatialAudioStream(7.1.4) failed: {}", e))?;

        let carrier_label = if max_dyn > 0 {
            format!(
                "ISpatialAudioClient 7.1.4 (Dolby Atmos / MAT 2.0, {} dynamic objects supported)",
                max_dyn
            )
        } else {
            "ISpatialAudioClient 7.1.4 (Static Bed — enable 'Dolby Atmos for Home Theater' in Windows Sound Settings for eARC heights)".to_string()
        };

        let mut spatial_state = SpatialAudio714State {
            objects: Vec::with_capacity(SPATIAL_714_STATIC_OBJECT_TYPES.len()),
            stream,
            _fmt_enum: fmt_enum,
            _spatial_client: sac,
            carrier_label,
        };
        // Activate all 12 static 7.1.4 bed objects in RustTracker's canonical 12-channel order:
        // [0:FL, 1:FR, 2:FC, 3:LFE, 4:SL, 5:SR, 6:BL(RL), 7:BR(RR), 8:TFL, 9:TFR, 10:TBL(TRL), 11:TBR(TRR)]
        spatial_state.activate_static_objects()?;

        Ok((
            spatial_state,
            event.into_raw(),
            max_frames.max(480),
            chosen_rate,
        ))
    }

    fn try_open_shared_client(
        device: &IMMDevice,
        channels: u16,
        rate: u32,
        channel_mask: u32,
        fmt: WasapiPcmFormat,
    ) -> Result<(IAudioClient, IAudioRenderClient, HANDLE, u32)> {
        let wf = build_wave_format(channels, rate, channel_mask, fmt);
        let wf_ptr = &wf as *const WAVEFORMATEXTENSIBLE as *const WAVEFORMATEX;

        let audio_client: IAudioClient = unsafe { device.Activate(CLSCTX_ALL, None)? };
        let mut default_period = 0i64;
        let mut min_period = 0i64;
        unsafe {
            let _ = audio_client.GetDevicePeriod(Some(&mut default_period), Some(&mut min_period));
        }
        let buffer_duration = if default_period > 0 {
            default_period.max(200_000)
        } else if min_period > 0 {
            min_period.max(200_000)
        } else {
            200_000
        };

        let stream_flags = AUDCLNT_STREAMFLAGS_EVENTCALLBACK
            | AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM
            | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY;

        unsafe {
            audio_client
                .Initialize(
                    AUDCLNT_SHAREMODE_SHARED,
                    stream_flags,
                    buffer_duration,
                    0,
                    wf_ptr,
                    None,
                )
                .map_err(|e| anyhow::anyhow!(e))?;
        }

        let event = OwnedHandle::new(unsafe { CreateEventW(None, false, false, None)? });
        unsafe {
            audio_client
                .SetEventHandle(event.as_raw())
                .map_err(|e| anyhow::anyhow!(e))?;
        }
        let buffer_frames = unsafe { audio_client.GetBufferSize()? };
        let render_client: IAudioRenderClient =
            unsafe { audio_client.GetService().map_err(|e| anyhow::anyhow!(e))? };
        Ok((audio_client, render_client, event.into_raw(), buffer_frames))
    }

    let stop_token = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let stop_token_thread = stop_token.clone();
    let shared_state_thread = shared_state.clone();
    let selected_dev_owned = selected_device_name.map(|s| s.to_string());
    let (init_tx, init_rx) =
        bounded::<Result<(u16, u32, WasapiPcmFormat, String, bool, String)>>(1);
    let (pipe_tx, pipe_rx) = bounded::<(
        rtrb::Consumer<AudioChunk>,
        rtrb::Producer<AudioChunk>,
        Sender<DspMessage>,
        Receiver<DspMessage>,
        Sender<()>,
    )>(1);

    let thread_handle = std::thread::spawn(move || {
        let _com_guard = ComGuard::init_multithreaded();
        unsafe {
            let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_TIME_CRITICAL);
        }

        let enumerator: IMMDeviceEnumerator =
            match unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) } {
                Ok(e) => e,
                Err(e) => {
                    let _ = init_tx.send(Err(anyhow::anyhow!(
                        "Failed to create MMDeviceEnumerator: {}",
                        e
                    )));
                    return;
                }
            };

        let mut candidate_devices: Vec<(IMMDevice, String)> = Vec::new();
        let push_unique_wasapi_dev = |list: &mut Vec<(IMMDevice, String)>, dev: IMMDevice| {
            let id = get_wasapi_device_id(&dev);
            let already = list
                .iter()
                .any(|(existing, _)| !id.is_empty() && get_wasapi_device_id(existing) == id);
            if !already {
                let name = get_wasapi_device_name(&dev).unwrap_or_else(|| "Unknown".to_string());
                list.push((dev, name));
            }
        };

        if let Some(ref target_name) = selected_dev_owned
            && let Ok(collection) =
                unsafe { enumerator.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE) }
        {
            let count = unsafe { collection.GetCount().unwrap_or(0) };
            let target_lower = target_name.to_lowercase();
            for i in 0..count {
                if let Ok(dev) = unsafe { collection.Item(i) } {
                    let name =
                        get_wasapi_device_name(&dev).unwrap_or_else(|| "Unknown".to_string());
                    let name_lower = name.to_lowercase();
                    if name_lower == target_lower
                        || name_lower.contains(&target_lower)
                        || target_lower.contains(&name_lower)
                    {
                        push_unique_wasapi_dev(&mut candidate_devices, dev);
                    }
                }
            }
        }

        if selected_dev_owned.is_none() {
            if let Ok(default_dev) =
                unsafe { enumerator.GetDefaultAudioEndpoint(eRender, eConsole) }
            {
                push_unique_wasapi_dev(&mut candidate_devices, default_dev);
            }
            if candidate_devices.is_empty()
                && let Ok(collection) =
                    unsafe { enumerator.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE) }
            {
                let count = unsafe { collection.GetCount().unwrap_or(0) };
                for i in 0..count {
                    if let Ok(dev) = unsafe { collection.Item(i) } {
                        let name =
                            get_wasapi_device_name(&dev).unwrap_or_else(|| "Unknown".to_string());
                        if is_relevant_audio_device(&name) {
                            push_unique_wasapi_dev(&mut candidate_devices, dev);
                        }
                    }
                }
            }
        }

        let channel_candidates: Vec<(u16, u32)> = vec![
            (12, 0x2D63F),
            (8, 0x63F),
            (8, 0xFF),
            (6, 0x3F),
            (6, 0x60F),
            (4, 0x33),
        ];

        let mut rate_candidates = Vec::with_capacity(3);
        for &r in &[target_rate.max(44100), 48000, 44100] {
            if !rate_candidates.contains(&r) {
                rate_candidates.push(r);
            }
        }

        let exclusive_fmt_candidates = [
            WasapiPcmFormat::I24In32,
            WasapiPcmFormat::F32,
            WasapiPcmFormat::I32,
            WasapiPcmFormat::I16,
        ];
        let shared_fmt_candidates = [
            WasapiPcmFormat::F32,
            WasapiPcmFormat::I24In32,
            WasapiPcmFormat::I32,
            WasapiPcmFormat::I16,
        ];

        let mut opened: Option<(
            IMMDevice,
            String,
            Option<(IAudioClient, IAudioRenderClient)>,
            HANDLE,
            u32,
            u16,
            u32,
            u32,
            WasapiPcmFormat,
            bool,
            Option<(crate::mpegh::Mpegh714Encoder, usize, String)>,
            Option<SpatialAudio714State>,
        )> = None;
        let mut last_err =
            anyhow::anyhow!("No multichannel WASAPI support detected on candidate endpoints");

        'dev_loop: for (dev, dev_name) in candidate_devices {
            let other_active_pid = device_has_other_active_audio_session(&dev);
            if let Some(pid) = other_active_pid {
                eprintln!(
                    "[audio] Endpoint '{}' has an active audio session from PID {}; sharing via Windows Spatial Audio / WASAPI Shared Mode (skipping Exclusive Mode).",
                    dev_name, pid
                );
            }

            let probe_client: Option<IAudioClient> = unsafe { dev.Activate(CLSCTX_ALL, None).ok() };
            let mix_channels = if let Some(ref pc) = probe_client {
                unsafe {
                    if let Ok(mix_ptr) = pc.GetMixFormat() {
                        let _mix_guard = CoTaskMemWaveFormat(mix_ptr);
                        (*mix_ptr).nChannels
                    } else {
                        2
                    }
                }
            } else {
                2
            };
            drop(probe_client);

            for &(ch, mask) in &channel_candidates {
                if ch == 12 && !mpegh_bitstream {
                    continue;
                }
                // 0. When 12-channel (7.1.4 / 11.1) output is enabled (`ch == 12 && mpegh_bitstream`),
                // first check if Windows Spatial Audio (`Dolby Atmos for Home Theater`, `GetMaxDynamicObjectCount() > 0`)
                // is active on the endpoint BEFORE probing `AUDCLNT_SHAREMODE_EXCLUSIVE` (since exclusive-mode
                // format/init calls can cause Windows `AudioDg.exe` to reset Spatial Sound to Off).
                // `ISpatialAudioClient` runs in Shared Mode inside `AudioDg.exe` alongside other desktop
                // apps (e.g. Chrome) without taking an Exclusive Mode hardware lock.
                if ch == 12 && mpegh_bitstream {
                    match try_open_spatial_audio_714_client(&dev, mix_channels) {
                        Ok((spatial, ev, max_frames, spatial_rate)) => {
                            eprintln!(
                                "[audio] Windows Spatial Audio 7.1.4 (11.1) negotiated on '{}': 12 static bed objects @ {} Hz [{}] (max {} frames/period)",
                                dev_name, spatial_rate, spatial.carrier_label, max_frames
                            );
                            opened = Some((
                                dev,
                                dev_name,
                                None,
                                ev,
                                max_frames,
                                12,
                                0x2D63F,
                                spatial_rate,
                                WasapiPcmFormat::F32,
                                false,
                                None,
                                Some(spatial),
                            ));
                            break 'dev_loop;
                        }
                        Err(e) => {
                            last_err = e;
                        }
                    }
                }

                for &rate in &rate_candidates {
                    // 1. Primary LPCM path: WASAPI Shared Mode whenever the Windows Shared Mode MixFormat
                    // itself has >= `ch` discrete channels (so AudioDg.exe outputs all `ch` channels natively
                    // without Exclusive Mode HDMI InfoFrame renegotiation or locking out other apps).
                    if mix_channels >= ch {
                        for &fmt in &shared_fmt_candidates {
                            match try_open_shared_client(&dev, ch, rate, mask, fmt) {
                                Ok((ac, rc, ev, buf_frames)) => {
                                    eprintln!(
                                        "[audio] WASAPI Shared Multichannel LPCM negotiated on '{}': {}ch (mask 0x{:X}) @ {} Hz [{}] (buffer {} frames)",
                                        dev_name,
                                        ch,
                                        mask,
                                        rate,
                                        fmt.label(),
                                        buf_frames
                                    );
                                    opened = Some((
                                        dev,
                                        dev_name,
                                        Some((ac, rc)),
                                        ev,
                                        buf_frames,
                                        ch,
                                        mask,
                                        rate,
                                        fmt,
                                        false,
                                        None,
                                        None,
                                    ));
                                    break 'dev_loop;
                                }
                                Err(e) => {
                                    last_err = e;
                                }
                            }
                        }
                    }

                    // 2. Fallback path: WASAPI Exclusive Mode LPCM (up to 8ch; standard HDMI LPCM maxes out
                    // at 8 channels, so skip `ch > 8` to avoid hammering the GPU HDMI driver with unsupported
                    // 12ch Exclusive LPCM probes). Only probe Exclusive Mode when `allow_exclusive` is true
                    // and no other process has an active audio session on the endpoint.
                    if allow_exclusive && other_active_pid.is_none() && mix_channels < ch && ch <= 8
                    {
                        for &fmt in &exclusive_fmt_candidates {
                            match try_open_exclusive_client(&dev, ch, rate, mask, fmt) {
                                Ok((ac, rc, ev, buf_frames)) => {
                                    eprintln!(
                                        "[audio] WASAPI Exclusive Multichannel LPCM negotiated on '{}': {}ch (mask 0x{:X}) @ {} Hz [{}] (buffer {} frames)",
                                        dev_name,
                                        ch,
                                        mask,
                                        rate,
                                        fmt.label(),
                                        buf_frames
                                    );
                                    opened = Some((
                                        dev,
                                        dev_name,
                                        Some((ac, rc)),
                                        ev,
                                        buf_frames,
                                        ch,
                                        mask,
                                        rate,
                                        fmt,
                                        true,
                                        None,
                                        None,
                                    ));
                                    break 'dev_loop;
                                }
                                Err(e) => {
                                    last_err = e;
                                }
                            }
                        }
                    }
                }

                // 3. Direct HDMI AVR fallback: probe native EDID IEC 61937-13 MPEG-H 3D Audio (CICP Layout 19)
                // when connected directly to an HDMI sink that advertises MPEG-H (`0x00000019` / `0x0000000f`).
                if allow_exclusive && other_active_pid.is_none() && ch == 12 && mpegh_bitstream {
                    match try_open_exclusive_mpegh_iec61937_client(&dev, false) {
                        Ok((ac, rc, ev, buf_frames, rate_factor, carrier_label)) => {
                            match crate::mpegh::Mpegh714Encoder::new(rate_factor as u8, true) {
                                Ok(enc) => {
                                    let carrier_frame_bytes = rate_factor;
                                    eprintln!(
                                        "[audio] WASAPI Exclusive MPEG-H 3D Audio 7.1.4 (11.1, CICP 19) negotiated on '{}': 12ch @ {} Hz via {} (buffer {} carrier frames)",
                                        dev_name,
                                        crate::mpegh::MPEGH_SAMPLE_RATE,
                                        carrier_label,
                                        buf_frames
                                    );
                                    opened = Some((
                                        dev,
                                        dev_name,
                                        Some((ac, rc)),
                                        ev,
                                        buf_frames,
                                        12,
                                        0x2D63F,
                                        crate::mpegh::MPEGH_SAMPLE_RATE,
                                        WasapiPcmFormat::I16,
                                        true,
                                        Some((enc, carrier_frame_bytes, carrier_label)),
                                        None,
                                    ));
                                    break 'dev_loop;
                                }
                                Err(e) => {
                                    unsafe {
                                        let _ = CloseHandle(ev);
                                    }
                                    drop(rc);
                                    drop(ac);
                                    last_err = e;
                                }
                            }
                        }
                        Err(e) => {
                            last_err = e;
                        }
                    }
                }
            }
        }

        // Declare `event` before WASAPI / Spatial Audio COM interfaces so reverse-declaration-order
        // unwinding always drops COM clients/streams before closing the Win32 event handle.
        let mut event = OwnedHandle::new(HANDLE::default());
        let (
            active_device,
            active_device_name,
            mut wasapi_clients,
            raw_event,
            mut buffer_frames,
            negotiated_channels,
            negotiated_mask,
            negotiated_rate,
            negotiated_fmt,
            is_exclusive,
            mut mpegh_state,
            mut spatial_state,
        ) = match opened {
            Some(v) => v,
            None => {
                let _ = init_tx.send(Err(last_err));
                return;
            }
        };
        event.reset(raw_event);

        let is_mpegh_iec_bitstream = mpegh_state.is_some();
        let is_spatial_714 = spatial_state.is_some();
        let is_11_1_active = is_mpegh_iec_bitstream || is_spatial_714;
        let mpegh_carrier_label = if let Some((_, _, ref label)) = mpegh_state {
            label.clone()
        } else if let Some(ref spatial) = spatial_state {
            spatial.carrier_label.clone()
        } else {
            String::new()
        };

        if init_tx
            .send(Ok((
                negotiated_channels,
                negotiated_rate,
                negotiated_fmt,
                active_device_name.clone(),
                is_11_1_active,
                mpegh_carrier_label,
            )))
            .is_err()
        {
            return;
        }

        let (mut ready_rx, mut free_tx, tx, stream_recycle_rx, _shutdown_guard) =
            match pipe_rx.recv() {
                Ok(pipes) => pipes,
                Err(_) => {
                    return;
                }
            };

        let hardware_channels = negotiated_channels as usize;
        let bytes_per_sample = negotiated_fmt.bytes_per_sample();
        let frame_bytes = if let Some((_, carrier_fb, _)) = mpegh_state.as_ref() {
            *carrier_fb
        } else {
            hardware_channels * bytes_per_sample
        };
        let window_size = calculate_power_of_two_window_size(negotiated_rate);

        let mut fft_buffer = vec![0.0f32; window_size];
        let mut channel_fft_buffers = vec![vec![0.0f32; window_size]; hardware_channels.max(12)];
        let mut fft_index = 0usize;
        let dsp_send_interval = (negotiated_rate as usize / 120).max(1);
        let mut frames_since_last_dsp_send = dsp_send_interval;

        let mut last_channel_vus = Vec::new();
        let mut last_spatial_channels = 2usize;
        let mut last_current_order = 0;
        let mut last_current_row = 0;
        let mut last_bpm = 0;
        let mut last_speed = 0;
        let mut last_current_seconds = 0.0;
        let mut last_current_row_string = String::new();
        let mut last_seek_epoch = 0u64;
        let mut upmixer_dsp = SurroundUpmixerDsp::new(negotiated_rate);
        let mut upmix_peak_vus = [0.0f32; 12];
        let mut current_chunk: Option<AudioChunk> = None;
        let mut chunk_frame_pos = 0usize;
        let mut warmup_silent_buffers =
            if is_exclusive && !is_mpegh_iec_bitstream && !is_spatial_714 {
                1u32
            } else {
                0u32
            };
        let startup_fade_frames = ((negotiated_rate as usize) * 35 / 1000).max(64);
        let mut startup_fade_pos = 0usize;
        let mut iec_byte_queue: std::collections::VecDeque<u8> = if is_mpegh_iec_bitstream {
            std::collections::VecDeque::with_capacity(65536 * 2)
        } else {
            std::collections::VecDeque::new()
        };
        let mut consecutive_render_errors = 0u32;

        let is_fatal_device_error = |hr: i32| -> bool {
            const AUDCLNT_E_DEVICE_INVALIDATED_HR: i32 = 0x88890004u32 as i32;
            const AUDCLNT_E_RESOURCES_INVALIDATED_HR: i32 = 0x88890026u32 as i32;
            const SPTLAUDCLNT_E_STREAM_NOT_AVAILABLE_HR: i32 = 0x88890106u32 as i32;
            const SPTLAUDCLNT_E_INTERNAL_HR: i32 = 0x8889010Du32 as i32;
            matches!(
                hr,
                AUDCLNT_E_DEVICE_INVALIDATED_HR
                    | AUDCLNT_E_RESOURCES_INVALIDATED_HR
                    | SPTLAUDCLNT_E_STREAM_NOT_AVAILABLE_HR
                    | SPTLAUDCLNT_E_INTERNAL_HR
            )
        };

        let (mut latest_seek_epoch, rt_control) = {
            let mut state = shared_state_thread
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            state.sync_rt_control();
            (state.seek_epoch, Arc::clone(&state.rt_control))
        };
        let is_paused_init = rt_control.is_paused();
        let mut stream_started = !is_mpegh_iec_bitstream && !is_paused_init;
        let mut fatal_err_msg: Option<String> = None;
        let mut logged_reacquire_wait = false;

        // Start the hardware stream:
        // - For ISpatialAudioObjectRenderStream, call `stream.Start()` before entering the event loop.
        // - For LPCM WASAPI, prime the buffer with silence before calling `audio_client.Start()`.
        // - For IEC 61937-13 MPEG-H bitstreaming, pre-fill the first DMA buffer with real IEC 61937
        //   bursts inside the loop before calling `audio_client.Start()`.
        let mut start_failed = false;
        if !is_paused_init {
            if let Some(ref spatial) = spatial_state {
                unsafe {
                    if let Err(e) = spatial.stream.Start() {
                        fatal_err_msg = Some(format!(
                            "[audio] ISpatialAudioObjectRenderStream::Start() failed: {:?}",
                            e
                        ));
                        rt_control.signal_audio_device_lost();
                        start_failed = true;
                    }
                }
            } else if !is_mpegh_iec_bitstream
                && let Some((ref audio_client, ref render_client)) = wasapi_clients
            {
                unsafe {
                    let padding = if is_exclusive {
                        0
                    } else {
                        audio_client.GetCurrentPadding().unwrap_or(0)
                    };
                    let prime_frames = buffer_frames.saturating_sub(padding);
                    if prime_frames > 0
                        && let Ok(buf_ptr) = render_client.GetBuffer(prime_frames)
                    {
                        std::ptr::write_bytes(buf_ptr, 0, (prime_frames as usize) * frame_bytes);
                        let _ = render_client
                            .ReleaseBuffer(prime_frames, AUDCLNT_BUFFERFLAGS_SILENT.0 as u32);
                    }
                    if let Err(e) = audio_client.Start() {
                        fatal_err_msg = Some(format!("[audio] WASAPI Start() failed: {:?}", e));
                        rt_control.signal_audio_device_lost();
                        start_failed = true;
                    }
                }
            }
        }

        let mut consecutive_wait_timeouts = 0u32;

        while !start_failed && !stop_token_thread.load(std::sync::atomic::Ordering::Relaxed) {
            let is_paused = rt_control.is_paused();
            let ctrl_epoch = rt_control.seek_epoch();
            if ctrl_epoch > latest_seek_epoch {
                latest_seek_epoch = ctrl_epoch;
            }
            let upmix_cfg = rt_control.load_upmix_config();

            if latest_seek_epoch > last_seek_epoch {
                last_seek_epoch = latest_seek_epoch;
                if let Some(stale) = current_chunk.take() {
                    let _ = free_tx.push(stale);
                }
                chunk_frame_pos = 0;
                iec_byte_queue.clear();
                if let Some((ref mut mpegh_encoder, _, _)) = mpegh_state {
                    mpegh_encoder.clear_accumulator();
                }
            } else if let Some(ref c) = current_chunk
                && c.seek_epoch < latest_seek_epoch
            {
                let stale = current_chunk.take().unwrap();
                let _ = free_tx.push(stale);
                chunk_frame_pos = 0;
            }
            flush_stale_ready_chunks(&mut ready_rx, &mut free_tx, latest_seek_epoch);

            // Stop active hardware stream / release Exclusive Mode lock while paused so we never
            // pump 100 Hz spatial objects or hold an Exclusive lock when playback is paused.
            if is_paused {
                consecutive_wait_timeouts = 0;
                if stream_started {
                    fft_buffer.fill(0.0);
                    for ch_buf in &mut channel_fft_buffers {
                        ch_buf.fill(0.0);
                    }
                }
                if let Some(ref mut spatial) = spatial_state {
                    if stream_started {
                        unsafe {
                            let _ = spatial.stream.Stop();
                        }
                        // Calling `Reset()` revokes all active `ISpatialAudioObject` instances, so
                        // release them beforehand and re-activate on resume inside
                        // `BeginUpdatingAudioObjects`.
                        spatial.objects.clear();
                        unsafe {
                            let _ = spatial.stream.Reset();
                        }
                        stream_started = false;
                    }
                    std::thread::sleep(std::time::Duration::from_millis(15));
                    continue;
                } else if is_exclusive {
                    if let Some((ac, rc)) = wasapi_clients.take() {
                        unsafe {
                            let _ = ac.Stop();
                            let _ = ac.Reset();
                        }
                        drop(rc);
                        drop(ac);
                        event.clear();
                        stream_started = false;
                        logged_reacquire_wait = false;
                    }
                    std::thread::sleep(std::time::Duration::from_millis(15));
                    continue;
                }
            }

            // Resume from pause: restart Spatial Audio stream or re-acquire Exclusive Mode lock.
            if !is_paused {
                if let Some(ref spatial) = spatial_state {
                    if !stream_started {
                        startup_fade_pos = 0;
                        consecutive_wait_timeouts = 0;
                        unsafe {
                            if let Err(e) = spatial.stream.Start() {
                                fatal_err_msg = Some(format!(
                                    "[audio] ISpatialAudioObjectRenderStream::Start() on resume failed: {:?}",
                                    e
                                ));
                                rt_control.signal_audio_device_lost();
                                break;
                            }
                        }
                        stream_started = true;
                    }
                } else if is_exclusive && wasapi_clients.is_none() {
                    if is_mpegh_iec_bitstream {
                        match try_open_exclusive_mpegh_iec61937_client(&active_device, false) {
                            Ok((new_ac, new_rc, new_ev, new_frames, _, _)) => {
                                buffer_frames = new_frames;
                                event.reset(new_ev);
                                wasapi_clients = Some((new_ac, new_rc));
                                iec_byte_queue.clear();
                                if let Some((ref mut mpegh_encoder, _, _)) = mpegh_state {
                                    mpegh_encoder.clear_accumulator();
                                }
                                startup_fade_pos = 0;
                                stream_started = false;
                                logged_reacquire_wait = false;
                            }
                            Err(e) => {
                                if !logged_reacquire_wait {
                                    eprintln!(
                                        "[audio] Waiting to re-acquire WASAPI Exclusive MPEG-H device: {:?}",
                                        e
                                    );
                                    logged_reacquire_wait = true;
                                }
                                std::thread::sleep(std::time::Duration::from_millis(100));
                                continue;
                            }
                        }
                    } else {
                        match try_open_exclusive_client(
                            &active_device,
                            negotiated_channels,
                            negotiated_rate,
                            negotiated_mask,
                            negotiated_fmt,
                        ) {
                            Ok((new_ac, new_rc, new_ev, new_frames)) => {
                                buffer_frames = new_frames;
                                event.reset(new_ev);
                                startup_fade_pos = 0;
                                warmup_silent_buffers = 1;
                                unsafe {
                                    if let Ok(buf_ptr) = new_rc.GetBuffer(buffer_frames) {
                                        std::ptr::write_bytes(
                                            buf_ptr,
                                            0,
                                            (buffer_frames as usize) * frame_bytes,
                                        );
                                        let _ = new_rc.ReleaseBuffer(
                                            buffer_frames,
                                            AUDCLNT_BUFFERFLAGS_SILENT.0 as u32,
                                        );
                                    }
                                    let _ = new_ac.Start();
                                }
                                wasapi_clients = Some((new_ac, new_rc));
                                stream_started = true;
                                logged_reacquire_wait = false;
                            }
                            Err(e) => {
                                if !logged_reacquire_wait {
                                    eprintln!(
                                        "[audio] Waiting to re-acquire WASAPI Exclusive LPCM device: {:?}",
                                        e
                                    );
                                    logged_reacquire_wait = true;
                                }
                                std::thread::sleep(std::time::Duration::from_millis(100));
                                continue;
                            }
                        }
                    }
                }
            }

            if stream_started {
                let wait_res = unsafe { WaitForSingleObject(event.as_raw(), 50) };
                if wait_res.0 != WAIT_OBJECT_0 {
                    if !is_paused {
                        consecutive_wait_timeouts += 1;
                        if consecutive_wait_timeouts >= 60 {
                            fatal_err_msg = Some(
                                "[audio] WASAPI/Spatial Audio event timed out for ~3s while playing; triggering device recovery"
                                    .to_string(),
                            );
                            rt_control.signal_audio_device_lost();
                            break;
                        }
                    }
                    continue;
                }
                consecutive_wait_timeouts = 0;
            }

            let mut frames_written = 0usize;
            let upmix_active = upmix_cfg.is_active_for_hardware(hardware_channels as i32);
            let need_all_channels =
                rt_control.need_gpu_spectrum() || rt_control.need_multichannel_raw();

            if let Some(ref mut spatial) = spatial_state {
                let mut dyn_count = 0u32;
                let mut avail_frames = 0u32;
                if let Err(e) = unsafe {
                    spatial
                        .stream
                        .BeginUpdatingAudioObjects(&mut dyn_count, &mut avail_frames)
                } {
                    consecutive_render_errors += 1;
                    if is_fatal_device_error(e.code().0) || consecutive_render_errors >= 8 {
                        fatal_err_msg = Some(format!(
                            "[audio] ISpatialAudioObjectRenderStream::BeginUpdatingAudioObjects failed: {:?}",
                            e
                        ));
                        rt_control.signal_audio_device_lost();
                        break;
                    }
                    continue;
                }
                if avail_frames == 0 {
                    unsafe {
                        let _ = spatial.stream.EndUpdatingAudioObjects();
                    }
                    continue;
                }

                if spatial.objects.len() < SPATIAL_714_STATIC_OBJECT_TYPES.len()
                    && let Err(e) = spatial.activate_static_objects()
                {
                    unsafe {
                        let _ = spatial.stream.EndUpdatingAudioObjects();
                    }
                    spatial.objects.clear();
                    consecutive_render_errors += 1;
                    if consecutive_render_errors >= 8 {
                        fatal_err_msg = Some(format!(
                            "[audio] Failed to re-activate Spatial Audio 7.1.4 static objects: {:?}",
                            e
                        ));
                        rt_control.signal_audio_device_lost();
                        break;
                    }
                    continue;
                }

                let frames_to_render = avail_frames as usize;
                let mut obj_ptrs = [std::ptr::null_mut::<f32>(); 12];
                let mut buffer_err = false;
                let mut buffer_err_code: Option<i32> = None;
                for (c, obj) in spatial.objects.iter().enumerate().take(12) {
                    let mut ptr: *mut u8 = std::ptr::null_mut();
                    let mut byte_len = 0u32;
                    match unsafe { obj.GetBuffer(&mut ptr, &mut byte_len) } {
                        Ok(()) if !ptr.is_null() && (byte_len as usize) >= frames_to_render * 4 => {
                            obj_ptrs[c] = ptr as *mut f32;
                        }
                        Ok(()) => {
                            buffer_err = true;
                            break;
                        }
                        Err(e) => {
                            buffer_err = true;
                            buffer_err_code = Some(e.code().0);
                            break;
                        }
                    }
                }
                if buffer_err {
                    unsafe {
                        let _ = spatial.stream.EndUpdatingAudioObjects();
                    }
                    spatial.objects.clear();
                    consecutive_render_errors += 1;
                    if buffer_err_code.is_some_and(is_fatal_device_error)
                        || consecutive_render_errors >= 8
                    {
                        fatal_err_msg = Some(format!(
                            "[audio] ISpatialAudioObject::GetBuffer failed (hr={:?}); triggering device recovery",
                            buffer_err_code
                        ));
                        rt_control.signal_audio_device_lost();
                        break;
                    }
                    continue;
                }

                if upmix_active {
                    upmixer_dsp.sync_config(&upmix_cfg, negotiated_rate);
                }

                while frames_written < frames_to_render {
                    if current_chunk.is_none() {
                        match ready_rx.pop() {
                            Ok(chunk) => {
                                if chunk.seek_epoch < latest_seek_epoch {
                                    let _ = free_tx.push(chunk);
                                    continue;
                                }
                                last_channel_vus.clear();
                                last_channel_vus.extend_from_slice(&chunk.channel_vus);
                                last_spatial_channels = (chunk.spatial_channels as usize).max(1);
                                last_current_order = chunk.current_order;
                                last_current_row = chunk.current_row;
                                last_bpm = chunk.bpm;
                                last_speed = chunk.speed;
                                last_current_seconds = chunk.current_seconds;
                                last_current_row_string.clear();
                                last_current_row_string.push_str(&chunk.current_row_string);
                                last_seek_epoch = chunk.seek_epoch;
                                if chunk.seek_epoch > latest_seek_epoch {
                                    latest_seek_epoch = chunk.seek_epoch;
                                }

                                if chunk.track_ended {
                                    rt_control.signal_track_ended();
                                }

                                current_chunk = Some(chunk);
                                chunk_frame_pos = 0;
                            }
                            Err(_) => {
                                let rem = frames_to_render - frames_written;
                                unsafe {
                                    for &ptr in &obj_ptrs {
                                        std::ptr::write_bytes(ptr.add(frames_written), 0, rem);
                                    }
                                }
                                break;
                            }
                        }
                    }

                    if let Some(chunk) = current_chunk.as_mut() {
                        let frames_available = chunk.valid_frames.saturating_sub(chunk_frame_pos);
                        let frames_needed = frames_to_render - frames_written;

                        if frames_available == 0 {
                            if let Some(c) = current_chunk.take() {
                                let _ = free_tx.push(c);
                            }
                            continue;
                        }

                        let to_copy = std::cmp::min(frames_available, frames_needed);
                        let src_ch = (chunk.spatial_channels as usize).max(1);
                        let target_upmix =
                            upmix_cfg.is_active_for(src_ch as i32, hardware_channels as i32);

                        if upmixer_dsp.is_blending_or_active(target_upmix) {
                            for i in 0..to_copy {
                                let src_frame_idx = chunk_frame_pos + i;
                                let dst_frame_idx = frames_written + i;
                                let fade_gain = if startup_fade_pos < startup_fade_frames {
                                    let t = startup_fade_pos as f32 / startup_fade_frames as f32;
                                    startup_fade_pos += 1;
                                    0.5 - 0.5 * (std::f32::consts::PI * t).cos()
                                } else {
                                    1.0
                                };
                                let frame_slice = &chunk.samples[src_frame_idx * hardware_channels
                                    ..(src_frame_idx + 1) * hardware_channels];
                                let out_channels = upmixer_dsp
                                    .process_multichannel_frame_for_hardware_blended(
                                        frame_slice,
                                        src_ch,
                                        &upmix_cfg,
                                        hardware_channels,
                                        target_upmix,
                                    );

                                // `spatial.objects` are activated in RustTracker's canonical 12-channel order:
                                // [0:FL, 1:FR, 2:FC, 3:LFE, 4:SL, 5:SR, 6:BL(RL), 7:BR(RR), 8:TFL, 9:TFR, 10:TBL(TRL), 11:TBR(TRR)].
                                for c in 0..12 {
                                    let s = (out_channels[c] * fade_gain).clamp(-1.0, 1.0);
                                    unsafe {
                                        *obj_ptrs[c].add(dst_frame_idx) = s;
                                    }
                                    upmix_peak_vus[c] = upmix_peak_vus[c].max(s.abs());
                                    if need_all_channels || c == 0 {
                                        channel_fft_buffers[c][fft_index] = s;
                                    }
                                }

                                let mono = compute_fft_mono_sample(frame_slice, src_ch) * fade_gain;
                                fft_buffer[fft_index] = mono.clamp(-1.0, 1.0);
                                fft_index = (fft_index + 1) % window_size;
                            }
                        } else {
                            for i in 0..to_copy {
                                let src_frame_idx = chunk_frame_pos + i;
                                let dst_frame_idx = frames_written + i;
                                let fade_gain = if startup_fade_pos < startup_fade_frames {
                                    let t = startup_fade_pos as f32 / startup_fade_frames as f32;
                                    startup_fade_pos += 1;
                                    0.5 - 0.5 * (std::f32::consts::PI * t).cos()
                                } else {
                                    1.0
                                };

                                let mut mono = 0.0f32;
                                for c in 0..12 {
                                    let sample = if c < src_ch && c < hardware_channels {
                                        let src_c = if src_ch >= 8 {
                                            match c {
                                                4 => 6, // Canonical SL <- 0x63F slot 6 (SL)
                                                5 => 7, // Canonical SR <- 0x63F slot 7 (SR)
                                                6 => 4, // Canonical BL <- 0x63F slot 4 (BL)
                                                7 => 5, // Canonical BR <- 0x63F slot 5 (BR)
                                                _ => c,
                                            }
                                        } else {
                                            c
                                        };
                                        (chunk.samples[src_frame_idx * hardware_channels + src_c]
                                            * fade_gain)
                                            .clamp(-1.0, 1.0)
                                    } else {
                                        0.0
                                    };
                                    unsafe {
                                        *obj_ptrs[c].add(dst_frame_idx) = sample;
                                    }
                                    let ch_weight = match c {
                                        0 | 1 => 0.5,
                                        2 => std::f32::consts::FRAC_1_SQRT_2,
                                        _ => 0.25,
                                    };
                                    mono += sample * ch_weight;
                                    if need_all_channels || c == 0 {
                                        channel_fft_buffers[c][fft_index] = sample;
                                    }
                                }

                                fft_buffer[fft_index] = mono.clamp(-1.0, 1.0);
                                fft_index = (fft_index + 1) % window_size;
                            }
                        }

                        chunk_frame_pos += to_copy;
                        frames_written += to_copy;
                    }
                }

                if let Err(e) = unsafe { spatial.stream.EndUpdatingAudioObjects() } {
                    consecutive_render_errors += 1;
                    if is_fatal_device_error(e.code().0) || consecutive_render_errors >= 8 {
                        fatal_err_msg = Some(format!(
                            "[audio] ISpatialAudioObjectRenderStream::EndUpdatingAudioObjects failed: {:?}",
                            e
                        ));
                        rt_control.signal_audio_device_lost();
                        break;
                    }
                    continue;
                }
                consecutive_render_errors = 0;
            } else if let Some((ref audio_client, ref render_client)) = wasapi_clients {
                let avail_frames = if is_exclusive {
                    buffer_frames
                } else {
                    let padding = match unsafe { audio_client.GetCurrentPadding() } {
                        Ok(p) => p,
                        Err(e) => {
                            consecutive_render_errors += 1;
                            if is_fatal_device_error(e.code().0) || consecutive_render_errors >= 8 {
                                fatal_err_msg = Some(format!(
                                    "[audio] WASAPI Shared GetCurrentPadding failed (device disconnected?): {:?}",
                                    e
                                ));
                                rt_control.signal_audio_device_lost();
                                break;
                            }
                            continue;
                        }
                    };
                    buffer_frames.saturating_sub(padding)
                };
                if avail_frames == 0 {
                    continue;
                }

                if is_paused || warmup_silent_buffers > 0 {
                    if is_paused {
                        startup_fade_pos = 0;
                    } else {
                        warmup_silent_buffers -= 1;
                    }
                    if let Ok(buf_ptr) = unsafe { render_client.GetBuffer(avail_frames) } {
                        unsafe {
                            std::ptr::write_bytes(
                                buf_ptr,
                                0,
                                (avail_frames as usize) * frame_bytes,
                            );
                            let _ = render_client
                                .ReleaseBuffer(avail_frames, AUDCLNT_BUFFERFLAGS_SILENT.0 as u32);
                            if !stream_started {
                                if let Err(e) = audio_client.Start() {
                                    fatal_err_msg =
                                        Some(format!("[audio] WASAPI Start() failed: {:?}", e));
                                    rt_control.signal_audio_device_lost();
                                    break;
                                }
                                stream_started = true;
                            }
                        }
                    }
                    continue;
                }

                let buf_ptr = match unsafe { render_client.GetBuffer(avail_frames) } {
                    Ok(ptr) => ptr,
                    Err(e) => {
                        consecutive_render_errors += 1;
                        if is_fatal_device_error(e.code().0) || consecutive_render_errors >= 8 {
                            fatal_err_msg = Some(format!(
                                "[audio] WASAPI GetBuffer failed (device disconnected?): {:?}",
                                e
                            ));
                            rt_control.signal_audio_device_lost();
                            break;
                        }
                        continue;
                    }
                };

                let frames_to_render = avail_frames as usize;
                let out_bytes = unsafe {
                    std::slice::from_raw_parts_mut(buf_ptr, frames_to_render * frame_bytes)
                };

                if upmix_active {
                    upmixer_dsp.sync_config(&upmix_cfg, negotiated_rate);
                }

                if let Some((ref mut mpegh_encoder, _, _)) = mpegh_state {
                    // Real-time 12-channel (7.1.4 / 11.1, CICP Layout 19) MPEG-H 3D Audio -> IEC 61937-13
                    // HDMI bitstream encoding path. Each 1024-sample @ 48 kHz audio frame produces one
                    // IEC 61937-13 burst covering 1024 * rate_factor carrier frames @ 192 kHz.
                    let needed_iec_bytes = out_bytes.len();
                    while iec_byte_queue.len() < needed_iec_bytes {
                        if current_chunk.is_none() {
                            let timeout = if !stream_started {
                                std::time::Duration::from_millis(100)
                            } else {
                                std::time::Duration::from_millis(15)
                            };
                            match pop_ready_with_timeout(
                                &mut ready_rx,
                                &mut free_tx,
                                &stop_token_thread,
                                latest_seek_epoch,
                                timeout,
                            ) {
                                Some(chunk) => {
                                    if chunk.seek_epoch < latest_seek_epoch {
                                        let _ = free_tx.push(chunk);
                                        continue;
                                    }
                                    last_channel_vus.clear();
                                    last_channel_vus.extend_from_slice(&chunk.channel_vus);
                                    last_spatial_channels =
                                        (chunk.spatial_channels as usize).max(1);
                                    last_current_order = chunk.current_order;
                                    last_current_row = chunk.current_row;
                                    last_bpm = chunk.bpm;
                                    last_speed = chunk.speed;
                                    last_current_seconds = chunk.current_seconds;
                                    last_current_row_string.clear();
                                    last_current_row_string.push_str(&chunk.current_row_string);
                                    last_seek_epoch = chunk.seek_epoch;
                                    if chunk.seek_epoch > latest_seek_epoch {
                                        latest_seek_epoch = chunk.seek_epoch;
                                    }

                                    if chunk.track_ended {
                                        rt_control.signal_track_ended();
                                    }

                                    current_chunk = Some(chunk);
                                    chunk_frame_pos = 0;
                                }
                                None => {
                                    break;
                                }
                            }
                        }

                        if let Some(chunk) = current_chunk.as_mut() {
                            let frames_available =
                                chunk.valid_frames.saturating_sub(chunk_frame_pos);
                            if frames_available == 0 {
                                if let Some(c) = current_chunk.take() {
                                    let _ = free_tx.push(c);
                                }
                                continue;
                            }

                            let src_ch = (chunk.spatial_channels as usize).max(1);
                            let target_upmix =
                                upmix_cfg.is_active_for(src_ch as i32, hardware_channels as i32);
                            let use_upmixer = upmixer_dsp.is_blending_or_active(target_upmix);

                            for _ in 0..frames_available {
                                let src_frame_idx = chunk_frame_pos;
                                let fade_gain = if startup_fade_pos < startup_fade_frames {
                                    let t = startup_fade_pos as f32 / startup_fade_frames as f32;
                                    startup_fade_pos += 1;
                                    0.5 - 0.5 * (std::f32::consts::PI * t).cos()
                                } else {
                                    1.0
                                };
                                let frame_slice = &chunk.samples[src_frame_idx * hardware_channels
                                    ..(src_frame_idx + 1) * hardware_channels];

                                if use_upmixer {
                                    let mut out_channels = upmixer_dsp
                                        .process_multichannel_frame_for_hardware_blended(
                                            frame_slice,
                                            src_ch,
                                            &upmix_cfg,
                                            hardware_channels,
                                            target_upmix,
                                        );
                                    for s in out_channels.iter_mut() {
                                        *s = (*s * fade_gain).clamp(-1.0, 1.0);
                                    }
                                    for c in 0..12 {
                                        let s = out_channels[c];
                                        upmix_peak_vus[c] = upmix_peak_vus[c].max(s.abs());
                                        if need_all_channels || c == 0 {
                                            channel_fft_buffers[c][fft_index] = s;
                                        }
                                    }
                                    let mono =
                                        compute_fft_mono_sample(frame_slice, src_ch) * fade_gain;
                                    fft_buffer[fft_index] = mono.clamp(-1.0, 1.0);
                                    fft_index = (fft_index + 1) % window_size;

                                    let _ = mpegh_encoder.push_rusttracker_714_frame(
                                        &out_channels,
                                        &mut iec_byte_queue,
                                    );
                                } else {
                                    let mut rt_frame = [0.0f32; 12];
                                    for c in 0..12 {
                                        let sample = if c < hardware_channels {
                                            (frame_slice[c] * fade_gain).clamp(-1.0, 1.0)
                                        } else {
                                            0.0
                                        };
                                        rt_frame[c] = sample;
                                    }
                                    if src_ch >= 8 {
                                        rt_frame.swap(4, 6);
                                        rt_frame.swap(5, 7);
                                    }
                                    let mut mono = 0.0f32;
                                    for c in 0..12 {
                                        let sample = rt_frame[c];
                                        let ch_weight = match c {
                                            0 | 1 => 0.5,
                                            2 => std::f32::consts::FRAC_1_SQRT_2,
                                            _ => 0.25,
                                        };
                                        mono += sample * ch_weight;
                                        if need_all_channels || c == 0 {
                                            channel_fft_buffers[c][fft_index] = sample;
                                        }
                                    }
                                    fft_buffer[fft_index] = mono.clamp(-1.0, 1.0);
                                    fft_index = (fft_index + 1) % window_size;

                                    let _ = mpegh_encoder
                                        .push_rusttracker_714_frame(&rt_frame, &mut iec_byte_queue);
                                }

                                chunk_frame_pos += 1;
                                frames_written += 1;
                                if iec_byte_queue.len() >= needed_iec_bytes {
                                    break;
                                }
                            }

                            if chunk_frame_pos >= chunk.valid_frames {
                                if let Some(c) = current_chunk.take() {
                                    let _ = free_tx.push(c);
                                }
                            }
                        }
                    }

                    let copy_bytes = iec_byte_queue.len().min(out_bytes.len());
                    for b in &mut out_bytes[..copy_bytes] {
                        *b = iec_byte_queue.pop_front().unwrap_or(0);
                    }
                    if copy_bytes < out_bytes.len() {
                        out_bytes[copy_bytes..].fill(0);
                    }
                } else {
                    while frames_written < frames_to_render {
                        if current_chunk.is_none() {
                            match ready_rx.pop() {
                                Ok(chunk) => {
                                    if chunk.seek_epoch < latest_seek_epoch {
                                        let _ = free_tx.push(chunk);
                                        continue;
                                    }
                                    last_channel_vus.clear();
                                    last_channel_vus.extend_from_slice(&chunk.channel_vus);
                                    last_spatial_channels =
                                        (chunk.spatial_channels as usize).max(1);
                                    last_current_order = chunk.current_order;
                                    last_current_row = chunk.current_row;
                                    last_bpm = chunk.bpm;
                                    last_speed = chunk.speed;
                                    last_current_seconds = chunk.current_seconds;
                                    last_current_row_string.clear();
                                    last_current_row_string.push_str(&chunk.current_row_string);
                                    last_seek_epoch = chunk.seek_epoch;
                                    if chunk.seek_epoch > latest_seek_epoch {
                                        latest_seek_epoch = chunk.seek_epoch;
                                    }

                                    if chunk.track_ended {
                                        rt_control.signal_track_ended();
                                    }

                                    current_chunk = Some(chunk);
                                    chunk_frame_pos = 0;
                                }
                                Err(_) => {
                                    out_bytes[frames_written * frame_bytes..].fill(0);
                                    break;
                                }
                            }
                        }

                        if let Some(chunk) = current_chunk.as_mut() {
                            let frames_available =
                                chunk.valid_frames.saturating_sub(chunk_frame_pos);
                            let frames_needed = frames_to_render - frames_written;

                            if frames_available == 0 {
                                if let Some(c) = current_chunk.take() {
                                    let _ = free_tx.push(c);
                                }
                                continue;
                            }

                            let to_copy = std::cmp::min(frames_available, frames_needed);

                            let src_ch = (chunk.spatial_channels as usize).max(1);
                            let target_upmix =
                                upmix_cfg.is_active_for(src_ch as i32, hardware_channels as i32);
                            if upmixer_dsp.is_blending_or_active(target_upmix) {
                                let active_ch = hardware_channels.min(12);
                                for i in 0..to_copy {
                                    let src_frame_idx = chunk_frame_pos + i;
                                    let dst_frame_idx = frames_written + i;
                                    let dst_byte_base = dst_frame_idx * frame_bytes;
                                    let fade_gain = if startup_fade_pos < startup_fade_frames {
                                        let t =
                                            startup_fade_pos as f32 / startup_fade_frames as f32;
                                        startup_fade_pos += 1;
                                        0.5 - 0.5 * (std::f32::consts::PI * t).cos()
                                    } else {
                                        1.0
                                    };
                                    let frame_slice = &chunk.samples[src_frame_idx
                                        * hardware_channels
                                        ..(src_frame_idx + 1) * hardware_channels];
                                    let out_channels = upmixer_dsp
                                        .process_multichannel_frame_for_hardware_blended(
                                            frame_slice,
                                            src_ch,
                                            &upmix_cfg,
                                            hardware_channels,
                                            target_upmix,
                                        );

                                    // Map upmixer output channels:
                                    //   out_channels = [0:FL, 1:FR, 2:FC, 3:LFE, 4:SL, 5:SR, 6:RL, 7:RR, 8:TFL, 9:TFR, 10:TRL, 11:TRR]
                                    // to physical WAVEFORMATEXTENSIBLE channel bit-order:
                                    //   for 0x63F (7.1) / 0x2D63F (7.1.4): [0:FL, 1:FR, 2:FC, 3:LFE, 4:BL(RL), 5:BR(RR), 6:SL, 7:SR, ...].
                                    for c in 0..hardware_channels {
                                        let raw_s = if (src_ch < 8 || hardware_channels > 8)
                                            && hardware_channels >= 8
                                            && (negotiated_mask & 0x630) == 0x630
                                        {
                                            match c {
                                                0..=3 => out_channels[c],
                                                4 => out_channels[6],
                                                5 => out_channels[7],
                                                6 => out_channels[4],
                                                7 => out_channels[5],
                                                8..=11 => out_channels[c],
                                                _ => 0.0,
                                            }
                                        } else if c < 12 {
                                            out_channels[c]
                                        } else {
                                            0.0
                                        };
                                        let out_s = raw_s * fade_gain;
                                        write_wasapi_sample(
                                            &mut out_bytes[dst_byte_base + c * bytes_per_sample
                                                ..dst_byte_base + (c + 1) * bytes_per_sample],
                                            out_s.clamp(-1.0, 1.0),
                                            negotiated_fmt,
                                        );
                                    }

                                    for c in 0..active_ch {
                                        let s = out_channels[c] * fade_gain;
                                        upmix_peak_vus[c] = upmix_peak_vus[c].max(s.abs());
                                        if need_all_channels || c == 0 {
                                            channel_fft_buffers[c][fft_index] = s;
                                        }
                                    }

                                    let mono =
                                        compute_fft_mono_sample(frame_slice, src_ch) * fade_gain;
                                    fft_buffer[fft_index] = mono.clamp(-1.0, 1.0);
                                    fft_index = (fft_index + 1) % window_size;
                                }
                            } else {
                                for i in 0..to_copy {
                                    let src_frame_idx = chunk_frame_pos + i;
                                    let dst_frame_idx = frames_written + i;
                                    let dst_byte_base = dst_frame_idx * frame_bytes;
                                    let fade_gain = if startup_fade_pos < startup_fade_frames {
                                        let t =
                                            startup_fade_pos as f32 / startup_fade_frames as f32;
                                        startup_fade_pos += 1;
                                        0.5 - 0.5 * (std::f32::consts::PI * t).cos()
                                    } else {
                                        1.0
                                    };

                                    let mut mono = 0.0f32;
                                    for c in 0..hardware_channels {
                                        let sample = (chunk.samples
                                            [src_frame_idx * hardware_channels + c]
                                            * fade_gain)
                                            .clamp(-1.0, 1.0);
                                        write_wasapi_sample(
                                            &mut out_bytes[dst_byte_base + c * bytes_per_sample
                                                ..dst_byte_base + (c + 1) * bytes_per_sample],
                                            sample,
                                            negotiated_fmt,
                                        );
                                        let ch_weight = match c {
                                            0 | 1 => {
                                                if hardware_channels == 1 {
                                                    1.0
                                                } else {
                                                    0.5
                                                }
                                            }
                                            2 => std::f32::consts::FRAC_1_SQRT_2,
                                            _ => 0.25,
                                        };
                                        mono += sample * ch_weight;
                                        if need_all_channels || c == 0 {
                                            channel_fft_buffers[c][fft_index] = sample;
                                        }
                                    }

                                    fft_buffer[fft_index] = mono.clamp(-1.0, 1.0);
                                    fft_index = (fft_index + 1) % window_size;
                                }
                            }

                            chunk_frame_pos += to_copy;
                            frames_written += to_copy;
                        }
                    }
                }

                unsafe {
                    if let Err(e) = render_client.ReleaseBuffer(avail_frames, 0) {
                        consecutive_render_errors += 1;
                        if is_fatal_device_error(e.code().0) || consecutive_render_errors >= 8 {
                            fatal_err_msg =
                                Some(format!("[audio] WASAPI ReleaseBuffer failed: {:?}", e));
                            rt_control.signal_audio_device_lost();
                            break;
                        }
                        continue;
                    }
                    consecutive_render_errors = 0;
                    if !stream_started {
                        if let Err(e) = audio_client.Start() {
                            fatal_err_msg = Some(format!("[audio] WASAPI Start() failed: {:?}", e));
                            rt_control.signal_audio_device_lost();
                            break;
                        }
                        stream_started = true;
                    }
                }
            }

            frames_since_last_dsp_send += frames_written;
            if frames_since_last_dsp_send >= dsp_send_interval
                && frames_written > 0
                && last_seek_epoch >= latest_seek_epoch
            {
                frames_since_last_dsp_send = 0;
                let play_time =
                    last_current_seconds + (chunk_frame_pos as f64 / negotiated_rate as f64);
                let (dsp_channels, vu_slice): (usize, &[f32]) = if upmix_cfg
                    .is_active_for(last_spatial_channels as i32, hardware_channels as i32)
                {
                    let active_ch = hardware_channels.min(12);
                    (active_ch, &upmix_peak_vus[..active_ch])
                } else {
                    (
                        hardware_channels.min(12).min(last_channel_vus.len().max(1)),
                        &last_channel_vus,
                    )
                };

                let active_dsp_channels = if need_all_channels { dsp_channels } else { 1 };
                if let Some(msg) = try_build_rt_dsp_message(
                    &stream_recycle_rx,
                    &fft_buffer,
                    &channel_fft_buffers,
                    fft_index,
                    window_size,
                    active_dsp_channels,
                    vu_slice,
                    last_current_order,
                    last_current_row,
                    last_bpm,
                    last_speed,
                    play_time,
                    &last_current_row_string,
                    last_seek_epoch,
                ) {
                    let _ = tx.try_send(msg);
                }
                if upmix_active {
                    upmix_peak_vus = [0.0f32; 12];
                }
            }
        }

        if let Some(ref mut spatial) = spatial_state {
            unsafe {
                let _ = spatial.stream.Stop();
            }
            spatial.objects.clear();
            unsafe {
                let _ = spatial.stream.Reset();
            }
        }
        if let Some((ref audio_client, _)) = wasapi_clients {
            unsafe {
                let _ = audio_client.Stop();
                let _ = audio_client.Reset();
            }
        }
        if let Some(msg) = fatal_err_msg {
            eprintln!("{}", msg);
        }
        drop(spatial_state);
        drop(wasapi_clients);
        event.clear();
        drop(active_device);
        drop(enumerator);
    });

    #[inline(always)]
    fn write_wasapi_sample(dst: &mut [u8], sample: f32, fmt: WasapiPcmFormat) {
        match fmt {
            WasapiPcmFormat::I24In32 => {
                // 24-bit signed PCM left-aligned in 32-bit container (MSB at bit 31, LSB at bit 8)
                let v = ((sample * 8_388_607.0).round() as i32).clamp(-8_388_608, 8_388_607) << 8;
                dst.copy_from_slice(&v.to_le_bytes());
            }
            WasapiPcmFormat::F32 => {
                dst.copy_from_slice(&sample.to_le_bytes());
            }
            WasapiPcmFormat::I32 => {
                let v = (sample as f64 * 2_147_483_647.0).round() as i32;
                dst.copy_from_slice(&v.to_le_bytes());
            }
            WasapiPcmFormat::I16 => {
                let v = (sample * 32_767.0).round().clamp(-32_768.0, 32_767.0) as i16;
                dst.copy_from_slice(&v.to_le_bytes());
            }
        }
    }

    let (
        negotiated_channels,
        negotiated_rate,
        _negotiated_fmt,
        _matched_dev_name,
        is_mpegh_bitstream,
        mpegh_carrier_label,
    ) = match init_rx.recv() {
        Ok(Ok(info)) => info,
        Ok(Err(e)) => {
            let _ = thread_handle.join();
            return Err(e);
        }
        Err(e) => {
            let _ = thread_handle.join();
            return Err(anyhow::anyhow!(
                "WASAPI Exclusive init channel closed unexpectedly: {}",
                e
            ));
        }
    };

    let mut audio_source = audio_source_opt
        .take()
        .ok_or_else(|| anyhow::anyhow!("No audio source available"))?;

    let max_frequency = {
        let mut state = shared_state.lock().unwrap_or_else(|e| e.into_inner());
        populate_state_from_audio_source(
            &mut state,
            audio_source.as_mut(),
            negotiated_channels as i32,
            negotiated_rate,
        );
        state.stats.mpegh_bitstream_active = is_mpegh_bitstream;
        state.stats.mpegh_carrier_info = mpegh_carrier_label;
        state.max_frequency
    };

    let (tx, rx) = bounded::<DspMessage>(32);
    let window_size = calculate_power_of_two_window_size(negotiated_rate);
    let hardware_channels = negotiated_channels as usize;
    let (stream_recycle_tx, stream_recycle_rx) =
        allocate_rt_dsp_pool(window_size, hardware_channels.clamp(1, 32));
    spawn_dsp_thread_with_recycle(
        rx,
        shared_state.clone(),
        negotiated_rate,
        max_frequency,
        window_size,
        Some(stream_recycle_tx),
    );
    let chunk_frames = 1024;
    let pool_size = ((negotiated_rate as usize * 8) / chunk_frames).clamp(384, 1024);

    let (ready_tx, ready_rx) = rtrb::RingBuffer::<AudioChunk>::new(pool_size);
    let (mut free_tx, free_rx) = rtrb::RingBuffer::<AudioChunk>::new(pool_size + 16);
    seed_audio_chunk_pool(&mut free_tx, pool_size, chunk_frames, hardware_channels);
    let (shutdown_tx, shutdown_rx) = bounded::<()>(1);

    spawn_media_decoder_threads(
        audio_source,
        shared_state.clone(),
        stop_token.clone(),
        ready_tx,
        free_rx,
        hardware_channels,
        negotiated_rate,
        chunk_frames,
        pool_size,
        4,
        file_path,
        Some(shutdown_rx),
    );

    if pipe_tx
        .send((ready_rx, free_tx, tx, stream_recycle_rx, shutdown_tx))
        .is_err()
    {
        stop_token.store(true, std::sync::atomic::Ordering::Relaxed);
        let _ = thread_handle.join();
        return Err(anyhow::anyhow!(
            "WASAPI Exclusive render thread exited before receiving audio pipes"
        ));
    }

    Ok(PlaybackHandle::Dummy(Some(thread_handle), stop_token))
}
