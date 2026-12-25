use super::*;
use crate::state::AppState;
use anyhow::{Context, Result};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use crossbeam_channel::{Receiver, Sender, bounded};
use std::sync::{Arc, Mutex};
use std::time::Instant;

pub fn start_audio_thread(
    file_path: &str,
    mic: bool,
    shared_state: Arc<Mutex<AppState>>,
) -> Result<PlaybackHandle> {
    let mut preloaded_source: Option<Box<dyn AudioSource>> = None;
    #[cfg(any(target_os = "windows", target_os = "linux"))]
    if !mic {
        let ext = std::path::Path::new(file_path)
            .extension()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_lowercase();
        let can_bitstream = matches!(
            ext.as_str(),
            "mkv"
                | "mp4"
                | "m2ts"
                | "ts"
                | "mts"
                | "mov"
                | "avi"
                | "mka"
                | "vob"
                | "aob"
                | "iso"
                | "dtshd"
                | "dts"
                | "ac3"
                | "eac3"
                | "thd"
                | "truehd"
                | "mlp"
        );
        let (passthrough, surround_upmix_enabled, force_stereo) = {
            let s = shared_state.lock().unwrap_or_else(|e| e.into_inner());
            (
                s.passthrough_enabled,
                s.surround_upmix.enabled,
                s.force_stereo_downmix,
            )
        };
        let should_try_bitstream = if passthrough
            && can_bitstream
            && !surround_upmix_enabled
            && !force_stereo
        {
            true
        } else if can_bitstream && !force_stereo {
            match load_audio_source(file_path) {
                Ok(src) => {
                    preloaded_source = Some(src);
                    false
                }
                Err(e) => {
                    eprintln!(
                        "[audio] Shared-mode software decode failed ({}), falling back to exclusive bitstream passthrough...",
                        e
                    );
                    true
                }
            }
        } else {
            false
        };
        if should_try_bitstream {
            {
                let mut state = shared_state.lock().unwrap_or_else(|e| e.into_inner());
                state.current_seconds = 0.0;
                state.lookahead_queue.clear();
                state.lookahead_sample_buffer.clear();
                state.lookahead_buffer_start_time = 0.0;
                state.lookahead_timeline = vec![0.0; 600 * 8];
                state.waveform_history.clear();
                state.raw_waveform.fill(0.0);
                state.track_ended = false;
            }
            let (tx, rx) = bounded::<DspMessage>(32);
            let stop_token = Arc::new(std::sync::atomic::AtomicBool::new(false));
            if let Ok((handle, decoder_rate, channels, codec_name, has_video, artist, duration)) =
                crate::bitstream::start_bitstream_thread(
                    file_path,
                    shared_state.clone(),
                    tx,
                    stop_token.clone(),
                )
            {
                let max_frequency = shared_state
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .max_frequency;
                let sample_rate = decoder_rate;
                let window_size = calculate_power_of_two_window_size(sample_rate);

                let is_lpcm = codec_name == "flac"
                    || codec_name == "pcm"
                    || codec_name == "alac"
                    || codec_name == "multichannel_pcm";
                let display_name = match codec_name.as_str() {
                    "truehd" => "TrueHD / Dolby Atmos",
                    "eac3" => "E-AC3 / Dolby Digital Plus",
                    "dts" => "DTS",
                    "ac3" => "AC3 / Dolby Digital",
                    "flac" => "FLAC Multi-Channel LPCM",
                    "pcm" => "Multi-Channel LPCM",
                    "alac" => "ALAC Multi-Channel LPCM",
                    _ => &codec_name,
                }
                .to_string();

                let video_suffix = if has_video {
                    " (Video available: 'v' to view)"
                } else {
                    ""
                };

                let default_artist = if is_lpcm {
                    "WASAPI Exclusive LPCM"
                } else {
                    "Bitstream Active"
                };
                let meta_artist = if !artist.is_empty() {
                    artist
                } else {
                    default_artist.to_string()
                };
                let meta_duration = duration;

                {
                    let mut state = shared_state.lock().unwrap_or_else(|e| e.into_inner());
                    state.artist = meta_artist;
                    state.module_type = if is_lpcm {
                        "Multi-Channel LPCM".to_string()
                    } else {
                        "Hardware Passthrough".to_string()
                    };
                    state.stats.bitstream_active = true;
                    state.stats.mpegh_bitstream_active = false;
                    state.stats.mpegh_carrier_info.clear();
                    state.is_dummy_audio_output = false;
                    state.current_sample_rate = sample_rate as f32;
                    state.duration_seconds = meta_duration;
                    let ch = (channels as i32).max(2);
                    state.num_channels = ch;
                    state.hardware_channels = ch;
                    state.channel_vus = vec![0.0; ch as usize];
                    state.peak_vus = vec![0.0; ch as usize];
                    state.has_video_stream = has_video;
                    state.video_info = Some(format!("{}{}", display_name, video_suffix));
                }

                spawn_dsp_thread(rx, shared_state, sample_rate, max_frequency, window_size);
                return Ok(PlaybackHandle::Bitstream(Some(handle), stop_token));
            }
        }
    }

    {
        let mut state = shared_state.lock().unwrap_or_else(|e| e.into_inner());
        state.stats.bitstream_active = false;
        state.stats.mpegh_bitstream_active = false;
        state.stats.mpegh_carrier_info.clear();
        state.is_dummy_audio_output = false;
        state.stats.audio_buffer_fill_pct = 0.0;
    }

    let host = cpal::default_host();
    let mut audio_source_opt = if mic {
        None
    } else if let Some(src) = preloaded_source.take() {
        Some(src)
    } else {
        Some(load_audio_source(file_path)?)
    };
    let rate = audio_source_opt
        .as_mut()
        .and_then(|a| a.get_intrinsic_sample_rate())
        .unwrap_or(48000);
    let target_rate: cpal::SampleRate = rate;
    let (
        force_stereo,
        surround_upmix_enabled,
        surround_upmix_user_overridden,
        passthrough_enabled,
        mpegh_bitstream,
        mpegh_user_overridden,
    ) = {
        let s = shared_state.lock().unwrap_or_else(|e| e.into_inner());
        (
            s.force_stereo_downmix,
            s.surround_upmix.enabled,
            s.surround_upmix.user_overridden,
            s.passthrough_enabled,
            s.surround_upmix.mpegh_bitstream,
            s.surround_upmix.mpegh_user_overridden,
        )
    };
    #[cfg(not(any(target_os = "windows", target_os = "linux")))]
    let _ = (mpegh_bitstream, mpegh_user_overridden);
    let is_native_atmos = audio_source_opt
        .as_ref()
        .is_some_and(|a| a.is_native_atmos());
    let source_channels = audio_source_opt
        .as_mut()
        .map(|a| a.get_num_channels() as u16)
        .unwrap_or(2);
    let target_channels = if force_stereo { 2 } else { source_channels };

    if mic {
        let selected_device_name = {
            let state = shared_state.lock().unwrap_or_else(|e| e.into_inner());
            state.selected_audio_device.clone()
        };
        let mut devices_to_try: Vec<cpal::Device> = Vec::new();
        let push_unique_input_device = |list: &mut Vec<cpal::Device>, dev: cpal::Device| {
            let dev_id = dev.id().ok();
            let dev_name = dev
                .description()
                .ok()
                .map(|desc| {
                    format!(
                        "{}:{:?}:{:?}",
                        format_cpal_device_name(&desc),
                        desc.device_type(),
                        desc.address()
                    )
                })
                .unwrap_or_default();
            let already = list.iter().any(|existing| {
                if let (Some(id_a), Ok(id_b)) = (dev_id.as_ref(), existing.id()) {
                    return *id_a == id_b;
                }
                let ex_name = existing
                    .description()
                    .ok()
                    .map(|desc| {
                        format!(
                            "{}:{:?}:{:?}",
                            format_cpal_device_name(&desc),
                            desc.device_type(),
                            desc.address()
                        )
                    })
                    .unwrap_or_default();
                !dev_name.is_empty() && dev_name == ex_name
            });
            if !already {
                list.push(dev);
            }
        };

        let rank_input_device = |dev: &cpal::Device| -> u8 {
            let Ok(desc) = dev.description() else {
                return 2;
            };
            let is_mic_or_headset = matches!(
                desc.device_type(),
                cpal::DeviceType::Microphone
                    | cpal::DeviceType::Headset
                    | cpal::DeviceType::Headphones
            );
            let is_primary_addr = desc
                .address()
                .is_none_or(|a| a.eq_ignore_ascii_case("bottom") || a.is_empty());
            match (is_mic_or_headset, is_primary_addr) {
                (true, true) => 0,
                (true, false) => 1,
                (false, _) => 2,
            }
        };

        if !is_default_audio_device_selection(selected_device_name.as_deref())
            && let Some(ref name) = selected_device_name
        {
            if let Some(default_dev) = host.default_input_device()
                && let Ok(desc) = default_dev.description()
                && is_usable_cpal_device_for_mode(&desc, true)
                && cpal_device_matches_name(&desc, name)
            {
                push_unique_input_device(&mut devices_to_try, default_dev);
            }
            if let Ok(devices) = host.input_devices() {
                let mut matched: Vec<cpal::Device> = devices
                    .filter(|d| {
                        d.description().is_ok_and(|desc| {
                            is_usable_cpal_device_for_mode(&desc, true)
                                && cpal_device_matches_name(&desc, name)
                        })
                    })
                    .collect();
                matched.sort_by_key(&rank_input_device);
                for d in matched {
                    push_unique_input_device(&mut devices_to_try, d);
                }
            }
        }

        if let Some(default_dev) = host.default_input_device() {
            push_unique_input_device(&mut devices_to_try, default_dev);
        }
        if let Ok(devices) = host.input_devices() {
            let mut others: Vec<cpal::Device> = devices
                .filter(|d| {
                    d.description().is_ok_and(|desc| {
                        is_usable_cpal_device_for_mode(&desc, true)
                            && is_relevant_cpal_device(&desc)
                    })
                })
                .collect();
            others.sort_by_key(&rank_input_device);
            for d in others {
                push_unique_input_device(&mut devices_to_try, d);
            }
        }

        if devices_to_try.is_empty() {
            return Err(anyhow::anyhow!("No input device available"));
        }

        let mut last_mic_err = anyhow::anyhow!("No candidate input device succeeded");
        for device in devices_to_try {
            let actual_device_name = device
                .description()
                .ok()
                .map(|desc| format_cpal_device_name(&desc))
                .filter(|n| {
                    !n.eq_ignore_ascii_case("Default Device") && !n.eq_ignore_ascii_case("default")
                })
                .or_else(|| {
                    selected_device_name
                        .clone()
                        .filter(|n| !is_default_audio_device_selection(Some(n)))
                })
                .unwrap_or_else(|| "Microphone".to_string());

            let mut candidate_configs: Vec<cpal::SupportedStreamConfig> = Vec::new();
            if let Ok(supported_configs_range) = device.supported_input_configs() {
                let mut input_configs: Vec<_> = supported_configs_range
                    .filter(|c| {
                        c.sample_format() == cpal::SampleFormat::F32
                            || c.sample_format() == cpal::SampleFormat::I16
                    })
                    .collect();
                input_configs.sort_by_key(|c| {
                    let rate_match =
                        c.min_sample_rate() <= target_rate && c.max_sample_rate() >= target_rate;
                    let is_f32 = c.sample_format() == cpal::SampleFormat::F32;
                    let ch_pref = c.channels() == 2 || c.channels() == 1;
                    (
                        std::cmp::Reverse(rate_match),
                        std::cmp::Reverse(is_f32),
                        std::cmp::Reverse(ch_pref),
                        std::cmp::Reverse(c.channels()),
                    )
                });
                for c in input_configs {
                    let rate = if c.min_sample_rate() <= target_rate
                        && c.max_sample_rate() >= target_rate
                    {
                        target_rate
                    } else {
                        c.max_sample_rate()
                    };
                    let resolved = c.with_sample_rate(rate);
                    if !candidate_configs.iter().any(|existing| {
                        existing.channels() == resolved.channels()
                            && existing.sample_rate() == resolved.sample_rate()
                            && existing.sample_format() == resolved.sample_format()
                    }) {
                        candidate_configs.push(resolved);
                        if candidate_configs.len() >= 4 {
                            break;
                        }
                    }
                }
            }
            if let Ok(default_cfg) = device.default_input_config()
                && matches!(
                    default_cfg.sample_format(),
                    cpal::SampleFormat::F32 | cpal::SampleFormat::I16 | cpal::SampleFormat::U16
                )
                && !candidate_configs.iter().any(|existing| {
                    existing.channels() == default_cfg.channels()
                        && existing.sample_rate() == default_cfg.sample_rate()
                        && existing.sample_format() == default_cfg.sample_format()
                })
            {
                candidate_configs.push(default_cfg);
            }

            if candidate_configs.is_empty() {
                last_mic_err = anyhow::anyhow!(
                    "No supported input config on device '{}'",
                    actual_device_name
                );
                continue;
            }

            for supported_config in candidate_configs {
                let config: cpal::StreamConfig = supported_config.into();
                let (tx, rx) = bounded::<DspMessage>(32);

                let stream_res = match supported_config.sample_format() {
                    cpal::SampleFormat::F32 => run_mic::<f32>(
                        &device,
                        &config,
                        shared_state.clone(),
                        tx,
                        rx.clone(),
                        config.sample_rate,
                    ),
                    cpal::SampleFormat::I16 => run_mic::<i16>(
                        &device,
                        &config,
                        shared_state.clone(),
                        tx,
                        rx.clone(),
                        config.sample_rate,
                    ),
                    cpal::SampleFormat::U16 => run_mic::<u16>(
                        &device,
                        &config,
                        shared_state.clone(),
                        tx,
                        rx.clone(),
                        config.sample_rate,
                    ),
                    _ => Err(anyhow::anyhow!("Unsupported sample format")),
                };

                match stream_res {
                    Ok((stream, stream_recycle_tx, keep_alive)) => {
                        let max_frequency = {
                            let mut state = shared_state.lock().unwrap_or_else(|e| e.into_inner());
                            state.artist = actual_device_name;
                            state.module_type = "Hardware Input".to_string();
                            state.duration_seconds = 0.0;
                            state.current_seconds = 0.0;
                            state.bitrate = None;
                            state.audio_tracks.clear();
                            state.selected_audio_track = 0;
                            state.active_audio_tracks.clear();
                            state.audio_track_volumes.clear();
                            state.tracker_channels = None;
                            state.tracker_patterns_by_order = std::sync::Arc::new(Vec::new());
                            state.tracker_row_history.clear();
                            state.current_tracker_row_string.clear();
                            state.num_samples = 0;
                            state.num_instruments = 0;
                            state.num_patterns = 0;
                            state.source_channels = config.channels as i32;
                            state.hardware_channels = config.channels as i32;
                            state.num_channels = config.channels as i32;
                            state.raw_channel_vus = vec![0.0; state.num_channels as usize];
                            state.channel_vus = vec![0.0; state.num_channels as usize];
                            state.peak_vus = vec![0.0; state.num_channels as usize];
                            state.bpm = 0;
                            state.speed = 0;
                            state.max_frequency = config.sample_rate as f32 / 2.0;
                            state.current_sample_rate = config.sample_rate as f32;
                            state.sync_rt_control();
                            state.max_frequency
                        };
                        let window_size = calculate_power_of_two_window_size(config.sample_rate);
                        spawn_dsp_thread_with_recycle(
                            rx,
                            shared_state,
                            config.sample_rate,
                            max_frequency,
                            window_size,
                            Some(stream_recycle_tx),
                        );
                        return Ok(PlaybackHandle::Cpal(
                            stream,
                            Arc::new(std::sync::atomic::AtomicBool::new(false)),
                            keep_alive,
                        ));
                    }
                    Err(e) => {
                        last_mic_err = e;
                    }
                }
            }
        }

        return Err(last_mic_err);
    }

    let shared_state_closure = shared_state.clone();
    let cpal_stream_result = (|| -> Result<PlaybackHandle> {
        let selected_device_name = {
            let state = shared_state_closure
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            state.selected_audio_device.clone()
        };

        let mut devices_to_try = Vec::new();
        let push_unique_device = |list: &mut Vec<cpal::Device>, dev: cpal::Device| {
            let d_name = dev
                .description()
                .map(|desc| format_cpal_device_name(&desc))
                .unwrap_or_else(|_| "Unknown Device".to_string());
            let already_present = list.iter().any(|existing| {
                existing
                    .description()
                    .map(|desc| format_cpal_device_name(&desc) == d_name)
                    .unwrap_or(false)
            });
            if !already_present {
                list.push(dev);
            }
        };

        if !is_default_audio_device_selection(selected_device_name.as_deref())
            && let Some(ref name) = selected_device_name
        {
            let mut is_default = false;

            // ALSA WORKAROUND: If the user selected the default device by name, ensure we use the REAL default host handle.
            // Matching by name in the output_devices() iterator on Linux can inadvertently pick a raw hardware endpoint
            // that bypasses PulseAudio/PipeWire and fails with ALSA `unable to open slave` lock errors.
            if let Some(default_dev) = host.default_output_device()
                && let Ok(desc) = default_dev.description()
                && cpal_device_matches_name(&desc, name)
            {
                push_unique_device(&mut devices_to_try, default_dev);
                is_default = true;
            }

            if !is_default && let Ok(devices) = host.output_devices() {
                for d in devices {
                    if let Ok(desc) = d.description()
                        && is_usable_cpal_device_for_mode(&desc, false)
                        && cpal_device_matches_name(&desc, name)
                    {
                        push_unique_device(&mut devices_to_try, d);
                        break;
                    }
                }
            }
        }

        if let Some(default_dev) = host.default_output_device() {
            let is_relevant = default_dev
                .description()
                .map(|desc| {
                    is_usable_cpal_device_for_mode(&desc, false) && is_relevant_cpal_device(&desc)
                })
                .unwrap_or(true);
            if is_relevant {
                push_unique_device(&mut devices_to_try, default_dev);
            }
        }
        if let Ok(devices) = host.output_devices() {
            for d in devices {
                let is_relevant = d
                    .description()
                    .map(|desc| {
                        is_usable_cpal_device_for_mode(&desc, false)
                            && is_relevant_cpal_device(&desc)
                    })
                    .unwrap_or(true);
                if is_relevant {
                    push_unique_device(&mut devices_to_try, d);
                }
            }
        }

        if devices_to_try.is_empty() {
            return Err(anyhow::anyhow!("No audio output devices found."));
        }

        let mut last_err = anyhow::anyhow!("No candidate audio device succeeded");
        for (dev_idx, device) in devices_to_try.into_iter().enumerate() {
            let device_name = device
                .description()
                .map(|desc| format_cpal_device_name(&desc))
                .unwrap_or_else(|_| "Unknown Device".to_string());

            // Reuse initial audio source for the first attempt, or reload if retrying on fallback device
            let mut attempt_audio_source_opt = if mic {
                None
            } else if let Some(src) = audio_source_opt.take() {
                Some(src)
            } else if let Some(src) = preloaded_source.take() {
                Some(src)
            } else {
                Some(load_audio_source(file_path)?)
            };

            let result = (|| -> Result<PlaybackHandle> {
                let base_device_channels = device
                    .default_output_config()
                    .ok()
                    .map(|c| c.channels())
                    .unwrap_or(2);
                #[cfg(target_os = "linux")]
                let default_device_channels = {
                    let is_default_cand = dev_idx == 0
                        && is_default_audio_device_selection(selected_device_name.as_deref());
                    let d_lower = device_name.to_lowercase();
                    if (is_default_cand
                        || d_lower == "default"
                        || d_lower.contains("pipewire")
                        || d_lower.contains("pulseaudio"))
                        && let Some(topo) = query_active_audio_sink_topology(false)
                    {
                        if let Ok(mut state) = shared_state_closure.lock() {
                            state.active_audio_sink_id = Some(topo.sink_id);
                            state.active_audio_sink_description = Some(topo.description);
                            state.active_audio_sink_channels = topo.channels;
                        }
                        topo.channels.max(1)
                    } else {
                        base_device_channels
                    }
                };
                #[cfg(not(target_os = "linux"))]
                let default_device_channels = base_device_channels;
                let effective_surround_upmix = if is_native_atmos {
                    false
                } else if surround_upmix_user_overridden {
                    surround_upmix_enabled
                } else {
                    !force_stereo
                        && !passthrough_enabled
                        && crate::state::SurroundUpmixConfig::should_enable_by_default(
                            source_channels as i32,
                            default_device_channels as i32,
                        )
                };

                // On Windows HDMI/DisplayPort/AVR endpoints where the Windows Shared Mode default
                // mix format is Stereo (default_device_channels <= 2), cpal only exposes
                // `GetMixFormat()` and AudioDg.exe downmixes any Shared Mode stream to 2.0 stereo.
                // Probe and open WASAPI Exclusive Mode multi-channel LPCM (up to 7.1 / 7.1.4) or
                // IEC 61937-13 MPEG-H 3D Audio 7.1.4 (11.1) directly on the endpoint so the HDMI
                // Audio InfoFrame switches to multi-channel surround.
                #[cfg(windows)]
                if !mic && !force_stereo {
                    let want_wasapi_upmix = if is_native_atmos {
                        false
                    } else if surround_upmix_user_overridden {
                        surround_upmix_enabled
                    } else {
                        true
                    };
                    let allow_exclusive = passthrough_enabled
                        || (surround_upmix_user_overridden && surround_upmix_enabled)
                        || mpegh_user_overridden
                        || target_channels > 2;
                    let wasapi_target_dev = if dev_idx == 0
                        && is_default_audio_device_selection(selected_device_name.as_deref())
                    {
                        None
                    } else {
                        Some(device_name.as_str())
                    };
                    match super::wasapi_exclusive::run_wasapi_exclusive_multichannel(
                        wasapi_target_dev,
                        &mut attempt_audio_source_opt,
                        shared_state_closure.clone(),
                        target_rate,
                        target_channels,
                        want_wasapi_upmix,
                        mpegh_bitstream,
                        allow_exclusive,
                        file_path,
                    ) {
                        Ok(handle) => {
                            if dev_idx > 0
                                && !is_default_audio_device_selection(
                                    selected_device_name.as_deref(),
                                )
                                && let Ok(mut state) = shared_state_closure.lock()
                            {
                                eprintln!(
                                    "[audio] Switched to available fallback audio device: '{}'",
                                    device_name
                                );
                                state.selected_audio_device = Some(device_name.clone());
                            }
                            return Ok(handle);
                        }
                        Err(e) => {
                            eprintln!(
                                "[audio] WASAPI Exclusive Multichannel probe on '{}': {:?} (falling back to CPAL)",
                                device_name, e
                            );
                        }
                    }
                }

                #[cfg(target_os = "linux")]
                if !mic
                    && !force_stereo
                    && mpegh_bitstream
                    && (effective_surround_upmix || target_channels >= 9)
                    && (mpegh_user_overridden
                        || (default_device_channels > 2
                            && default_device_channels < 12
                            && device_name.to_lowercase().contains("hdmi")))
                {
                    match super::mpegh_output::run_linux_pipewire_mpegh_714(
                        &mut attempt_audio_source_opt,
                        shared_state_closure.clone(),
                        file_path,
                    ) {
                        Ok(handle) => {
                            return Ok(handle);
                        }
                        Err(e) => {
                            eprintln!(
                                "[audio] Linux PipeWire MPEG-H 3D Audio 7.1.4 probe on '{}': {:?} (falling back to CPAL)",
                                device_name, e
                            );
                        }
                    }
                }

                // Only request >2 output channels for surround upmix when the OS audio endpoint
                // is actually configured for multi-channel surround (>2ch). On standard stereo/mono
                // speakers (default_device_channels <= 2), surround upmix is bypassed completely
                // and hardware_channels stays at the native stereo/mono channel count.
                let upmix_to_multichannel_hw =
                    effective_surround_upmix && default_device_channels > 2;
                let device_target_channels = resolve_device_target_channels(
                    force_stereo,
                    default_device_channels,
                    target_channels,
                );

                let mut candidate_configs: Vec<cpal::SupportedStreamConfig> = Vec::new();
                if let Ok(supported_configs_range) = device.supported_output_configs() {
                    let mut configs: Vec<_> = supported_configs_range
                        .filter(|c| {
                            c.sample_format() == cpal::SampleFormat::F32
                                || c.sample_format() == cpal::SampleFormat::I16
                        })
                        .collect();

                    configs.sort_by_key(|c| {
                        rank_output_config_key(
                            c.channels(),
                            c.min_sample_rate(),
                            c.max_sample_rate(),
                            c.sample_format(),
                            device_target_channels,
                            target_rate,
                            upmix_to_multichannel_hw,
                            force_stereo,
                        )
                    });

                    for c in configs {
                        let rate = if c.min_sample_rate() <= target_rate
                            && c.max_sample_rate() >= target_rate
                        {
                            target_rate
                        } else {
                            c.max_sample_rate()
                        };
                        let resolved = c.with_sample_rate(rate);
                        if !candidate_configs.iter().any(|existing| {
                            existing.channels() == resolved.channels()
                                && existing.sample_rate() == resolved.sample_rate()
                                && existing.sample_format() == resolved.sample_format()
                        }) {
                            candidate_configs.push(resolved);
                            if candidate_configs.len() >= 4 {
                                break;
                            }
                        }
                    }
                }

                if let Ok(default_cfg) = device.default_output_config()
                    && matches!(
                        default_cfg.sample_format(),
                        cpal::SampleFormat::F32 | cpal::SampleFormat::I16 | cpal::SampleFormat::U16
                    )
                    && !candidate_configs.iter().any(|existing| {
                        existing.channels() == default_cfg.channels()
                            && existing.sample_rate() == default_cfg.sample_rate()
                            && existing.sample_format() == default_cfg.sample_format()
                    })
                {
                    candidate_configs.push(default_cfg);
                }

                if candidate_configs.is_empty() {
                    return Err(anyhow::anyhow!("No supported output config on device"));
                }

                let mut last_cfg_err = anyhow::anyhow!("No output config succeeded on device");
                for supported_config in candidate_configs {
                    let config: cpal::StreamConfig = supported_config.into();
                    let (tx, rx) = bounded::<DspMessage>(32);
                    let window_size = calculate_power_of_two_window_size(config.sample_rate);

                    let stream_res = match supported_config.sample_format() {
                        cpal::SampleFormat::F32 => run::<f32>(
                            &device,
                            &config,
                            &mut attempt_audio_source_opt,
                            shared_state_closure.clone(),
                            tx,
                            rx.clone(),
                            config.sample_rate,
                            0.0,
                            window_size,
                            file_path,
                        ),
                        cpal::SampleFormat::I16 => run::<i16>(
                            &device,
                            &config,
                            &mut attempt_audio_source_opt,
                            shared_state_closure.clone(),
                            tx,
                            rx.clone(),
                            config.sample_rate,
                            0.0,
                            window_size,
                            file_path,
                        ),
                        cpal::SampleFormat::U16 => run::<u16>(
                            &device,
                            &config,
                            &mut attempt_audio_source_opt,
                            shared_state_closure.clone(),
                            tx,
                            rx.clone(),
                            config.sample_rate,
                            0.0,
                            window_size,
                            file_path,
                        ),
                        _ => Err(anyhow::anyhow!("Unsupported sample format")),
                    };

                    match stream_res {
                        Ok((stream, stop_token, stream_recycle_tx, keep_alive)) => {
                            let max_frequency = {
                                shared_state_closure
                                    .lock()
                                    .unwrap_or_else(|e| e.into_inner())
                                    .max_frequency
                            };
                            spawn_dsp_thread_with_recycle(
                                rx,
                                shared_state_closure.clone(),
                                config.sample_rate,
                                max_frequency,
                                window_size,
                                Some(stream_recycle_tx),
                            );
                            if dev_idx > 0
                                && !is_default_audio_device_selection(
                                    selected_device_name.as_deref(),
                                )
                                && let Ok(mut state) = shared_state_closure.lock()
                            {
                                eprintln!(
                                    "[audio] Switched to available fallback audio device: '{}'",
                                    device_name
                                );
                                state.selected_audio_device = Some(device_name.clone());
                            }
                            return Ok(PlaybackHandle::Cpal(stream, stop_token, keep_alive));
                        }
                        Err(e) => {
                            last_cfg_err = e;
                        }
                    }
                }

                Err(last_cfg_err)
            })();

            match result {
                Ok(handle) => {
                    return Ok(handle);
                }
                Err(err) => {
                    if audio_source_opt.is_none() {
                        audio_source_opt = attempt_audio_source_opt;
                    }
                    eprintln!(
                        "Warning: Failed to create/play audio stream on device '{}': {:?}",
                        device_name, err
                    );
                    last_err = err;
                }
            }
        }

        Err(last_err)
    })();

    match cpal_stream_result {
        Ok(handle) => Ok(handle),
        Err(err) => {
            if mic {
                return Err(err);
            }
            eprintln!(
                "Warning: CPAL audio stream creation failed: {:?}. Falling back to silent dummy device.",
                err
            );

            if let Some(mut audio_source) = audio_source_opt
                .take()
                .or_else(|| load_audio_source(file_path).ok())
            {
                let sample_rate = target_rate;
                let window_size = calculate_power_of_two_window_size(sample_rate);
                let (tx, rx) = bounded::<DspMessage>(32);

                {
                    let mut state = shared_state.lock().unwrap_or_else(|e| e.into_inner());
                    state.is_dummy_audio_output = true;
                    populate_state_from_audio_source(
                        &mut state,
                        audio_source.as_mut(),
                        2,
                        sample_rate,
                    );
                }

                let (stream_recycle_tx, stream_recycle_rx) = allocate_rt_dsp_pool(window_size, 2);
                let max_frequency = {
                    shared_state
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .max_frequency
                };
                spawn_dsp_thread_with_recycle(
                    rx,
                    shared_state.clone(),
                    sample_rate,
                    max_frequency,
                    window_size,
                    Some(stream_recycle_tx),
                );

                run_dummy(
                    audio_source,
                    shared_state,
                    tx,
                    stream_recycle_rx,
                    sample_rate,
                    window_size,
                    file_path,
                )
            } else {
                Err(anyhow::anyhow!(
                    "CPAL audio stream creation failed: {:?}, and no audio source was available for fallback.",
                    err
                ))
            }
        }
    }
}

pub(in crate::audio) fn populate_state_from_audio_source(
    state: &mut AppState,
    audio_source: &mut dyn AudioSource,
    hardware_channels: i32,
    sample_rate: u32,
) {
    state.current_seconds = 0.0;
    state.lookahead_queue.clear();
    state.lookahead_sample_buffer.clear();
    state.lookahead_buffer_start_time = 0.0;
    state.lookahead_timeline = vec![0.0; 600 * 8];
    state.waveform_history.clear();
    state.raw_waveform.fill(0.0);
    state.track_ended = false;
    state.artist = audio_source.get_artist();
    state.module_type = audio_source.get_type();
    state.duration_seconds = audio_source.get_duration_seconds();
    let tracker_channels = audio_source.get_tracker_channels();
    state.hardware_channels = hardware_channels;
    let source_channels = audio_source.get_num_channels();
    state.source_channels = source_channels;
    state.is_native_atmos = audio_source.is_native_atmos();
    if hardware_channels <= 2
        || state.is_native_atmos
        || !crate::state::SurroundUpmixConfig::can_upmix(source_channels, hardware_channels)
    {
        state.surround_upmix.enabled = false;
    } else if !state.surround_upmix.user_overridden {
        state.surround_upmix.enabled = !state.force_stereo_downmix
            && !state.passthrough_enabled
            && crate::state::SurroundUpmixConfig::should_enable_by_default(
                source_channels,
                hardware_channels,
            );
    }
    state.num_channels = if state
        .surround_upmix
        .is_active_for(source_channels, hardware_channels)
    {
        hardware_channels.min(12)
    } else if let Some(tc) = tracker_channels {
        tc + 2
    } else {
        audio_source.get_num_channels()
    };
    state.channel_vus = vec![0.0; state.num_channels as usize];
    state.peak_vus = vec![0.0; state.num_channels as usize];
    state.bpm = audio_source.get_tempo();
    state.speed = audio_source.get_speed();
    state.video_info = audio_source.get_video_info();
    state.max_frequency = audio_source
        .get_intrinsic_sample_rate()
        .map(|r| r as f32 / 2.0)
        .unwrap_or(10000.0);
    state.current_sample_rate = sample_rate as f32;
    state.num_samples = audio_source.get_num_samples();
    state.num_instruments = audio_source.get_num_instruments();
    state.num_patterns = audio_source.get_num_patterns();
    state.bitrate = audio_source.get_bitrate();
    state.stats.audio_bitrate_kbps = state.bitrate;
    state.stats.video_fps = audio_source.get_video_fps();
    state.stats.video_bitrate_kbps = audio_source.get_video_bitrate();
    state.audio_tracks = audio_source.get_audio_tracks();
    state.selected_audio_track = audio_source.get_selected_audio_track();
    state.active_audio_tracks = audio_source.get_active_audio_tracks();
    state.audio_track_volumes = vec![1.0; state.audio_tracks.len()];
    state.multi_track_mix_mode = state.active_audio_tracks.len() > 1;
    state.audio_track_request = None;
    state.audio_mix_request = None;
    state.has_video_stream = audio_source.has_video_stream();
    state.tracker_channels = tracker_channels;
    state.tracker_patterns_by_order = std::sync::Arc::new(audio_source.pre_format_tracker_data());
    state.sync_rt_control();
}

pub(in crate::audio) fn push_chunk_lookahead_slices(
    state: &mut AppState,
    chunk: &AudioChunk,
    frames_read: usize,
    hardware_channels: usize,
    sample_rate: u32,
) {
    if frames_read == 0 || hardware_channels == 0 || sample_rate == 0 {
        return;
    }
    let slice_frames = ((sample_rate as f64 * 0.01).round() as usize).max(16);
    let valid_samples = frames_read * hardware_channels;

    let existing_end_time = state.lookahead_buffer_start_time
        + (state.lookahead_sample_buffer.len() / hardware_channels) as f64 / sample_rate as f64;
    if state.lookahead_sample_buffer.is_empty()
        || (chunk.current_seconds - existing_end_time).abs() > 0.05
    {
        state.lookahead_sample_buffer.clear();
        state.lookahead_buffer_start_time = chunk.current_seconds;
    }
    state
        .lookahead_sample_buffer
        .extend_from_slice(&chunk.samples[..valid_samples]);

    let buffer_frames = state.lookahead_sample_buffer.len() / hardware_channels;
    let full_slices = buffer_frames / slice_frames;

    for s in 0..full_slices {
        let start_f = s * slice_frames;
        let end_f = start_f + slice_frames;
        let slice_time = state.lookahead_buffer_start_time + (start_f as f64 / sample_rate as f64);

        let mut min_l = 0.0f32;
        let mut max_l = 0.0f32;
        let mut min_r = 0.0f32;
        let mut max_r = 0.0f32;
        let mut sq_l = 0.0f32;
        let mut sq_r = 0.0f32;
        let mut bass_acc = 0.0f32;
        let mut treb_acc = 0.0f32;

        let cnt = slice_frames as f32;
        let mut prev_l = 0.0f32;
        for i in start_f..end_f {
            let frame_slice =
                &state.lookahead_sample_buffer[i * hardware_channels..(i + 1) * hardware_channels];
            let l = get_downmixed_sample(hardware_channels as u16, frame_slice, 2, 0);
            let r = get_downmixed_sample(hardware_channels as u16, frame_slice, 2, 1);

            min_l = min_l.min(l);
            max_l = max_l.max(l);
            min_r = min_r.min(r);
            max_r = max_r.max(r);
            sq_l += l * l;
            sq_r += r * r;

            let mono = (l + r) * 0.5;
            let diff = if i > start_f { (l - prev_l).abs() } else { 0.0 };
            prev_l = l;

            bass_acc += mono.abs();
            treb_acc += diff * 2.0;
        }

        let rms_l = (sq_l / cnt).sqrt().min(1.0);
        let rms_r = (sq_r / cnt).sqrt().min(1.0);
        let bass = (bass_acc / cnt * 2.0).min(1.0);
        let treble = (treb_acc / cnt * 2.0).min(1.0);

        while let Some((t, _)) = state.lookahead_queue.back() {
            if *t >= slice_time - 0.0001 {
                state.lookahead_queue.pop_back();
            } else {
                break;
            }
        }

        state.lookahead_queue.push_back((
            slice_time,
            [
                min_l.clamp(-1.0, 1.0),
                max_l.clamp(-1.0, 1.0),
                min_r.clamp(-1.0, 1.0),
                max_r.clamp(-1.0, 1.0),
                rms_l,
                rms_r,
                bass,
                treble,
            ],
        ));
    }

    let consumed_samples = full_slices * slice_frames * hardware_channels;
    if consumed_samples > 0 {
        state.lookahead_sample_buffer.drain(0..consumed_samples);
        state.lookahead_buffer_start_time +=
            (full_slices * slice_frames) as f64 / sample_rate as f64;
    }

    while state.lookahead_queue.len() > 1800 {
        state.lookahead_queue.pop_front();
    }
    let AppState {
        ref lookahead_queue,
        ref raw_waveform,
        ref raw_channel_vus,
        current_seconds,
        ref mut lookahead_timeline,
        ..
    } = *state;
    update_lookahead_timeline_from_queue(
        lookahead_queue,
        raw_waveform,
        raw_channel_vus,
        current_seconds,
        lookahead_timeline,
    );
}

pub(in crate::audio) fn seed_audio_chunk_pool(
    free_tx: &mut rtrb::Producer<AudioChunk>,
    pool_size: usize,
    chunk_frames: usize,
    hardware_channels: usize,
) {
    for _ in 0..pool_size {
        let _ = free_tx.push(AudioChunk {
            samples: vec![0.0; chunk_frames * hardware_channels],
            valid_frames: 0,
            channel_vus: Vec::with_capacity(32),
            left_peak: 0.0,
            right_peak: 0.0,
            current_order: 0,
            current_row: 0,
            bpm: 0,
            speed: 0,
            current_seconds: 0.0,
            current_row_string: String::with_capacity(128),
            tracker_channels: None,
            spatial_channels: 0,
            track_ended: false,
            seek_epoch: 0,
        });
    }
}

#[inline]
pub(in crate::audio) fn flush_stale_ready_chunks(
    ready_rx: &mut rtrb::Consumer<AudioChunk>,
    free_tx: &mut rtrb::Producer<AudioChunk>,
    latest_seek_epoch: u64,
) {
    while let Ok(peeked) = ready_rx.peek() {
        if peeked.seek_epoch < latest_seek_epoch {
            if let Ok(stale) = ready_rx.pop() {
                let _ = free_tx.push(stale);
            }
        } else {
            break;
        }
    }
}

pub(in crate::audio) fn pop_ready_with_timeout(
    ready_rx: &mut rtrb::Consumer<AudioChunk>,
    free_tx: &mut rtrb::Producer<AudioChunk>,
    stop_token: &std::sync::atomic::AtomicBool,
    latest_seek_epoch: u64,
    timeout: std::time::Duration,
) -> Option<AudioChunk> {
    let deadline = Instant::now() + timeout;
    loop {
        flush_stale_ready_chunks(ready_rx, free_tx, latest_seek_epoch);
        if let Ok(chunk) = ready_rx.pop() {
            return Some(chunk);
        }
        if stop_token.load(std::sync::atomic::Ordering::Relaxed)
            || ready_rx.is_abandoned()
            || Instant::now() >= deadline
        {
            return None;
        }
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
}

pub(in crate::audio) fn process_decoder_state_requests(
    state: &mut AppState,
    audio_source: &mut dyn AudioSource,
    mut clear_video_packets: impl FnMut(),
) -> bool {
    let mut seeked = false;
    if let Some(mix_req) = state.audio_mix_request.take()
        && !mix_req.is_empty()
    {
        let mut new_active: Vec<usize> = mix_req.iter().map(|&(idx, _)| idx).collect();
        new_active.sort();
        let current_active = audio_source.get_active_audio_tracks();
        let tracks_changed = new_active != current_active;
        let play_pos = state.current_seconds;
        if audio_source.set_active_audio_tracks(&mix_req).is_ok() {
            if tracks_changed {
                audio_source.set_position_seconds(play_pos);
                state.audio_track_request = None;
            }
            state.active_audio_tracks = audio_source.get_active_audio_tracks();
            if let Some(&first_idx) = state.active_audio_tracks.first() {
                state.selected_audio_track = first_idx;
            }
            let source_channels = audio_source.get_num_channels();
            state.source_channels = source_channels;
            state.is_native_atmos = audio_source.is_native_atmos();
            if state.hardware_channels <= 2
                || state.is_native_atmos
                || !crate::state::SurroundUpmixConfig::can_upmix(
                    source_channels,
                    state.hardware_channels,
                )
            {
                state.surround_upmix.enabled = false;
            } else if !state.surround_upmix.user_overridden {
                state.surround_upmix.enabled = !state.force_stereo_downmix
                    && !state.passthrough_enabled
                    && crate::state::SurroundUpmixConfig::should_enable_by_default(
                        source_channels,
                        state.hardware_channels,
                    );
            }
            state.num_channels = if state
                .surround_upmix
                .is_active_for(source_channels, state.hardware_channels)
            {
                state.hardware_channels.min(12)
            } else {
                audio_source.get_num_channels()
            };
            let ch_count = state.num_channels as usize;
            state.channel_vus.resize(ch_count, 0.0);
            state.peak_vus.resize(ch_count, 0.0);
            state.module_type = audio_source.get_type();
            state.bitrate = audio_source.get_bitrate();
            state.stats.audio_bitrate_kbps = state.bitrate;
            state.multi_track_mix_mode = state.active_audio_tracks.len() > 1;

            let num_tracks = state.audio_tracks.len().max(1);
            if state.audio_track_volumes.len() != num_tracks {
                state.audio_track_volumes = vec![1.0; num_tracks];
            }
            for &(idx, vol) in &mix_req {
                if idx < state.audio_track_volumes.len() {
                    state.audio_track_volumes[idx] = vol;
                }
            }

            if tracks_changed {
                let mix_desc = if state.active_audio_tracks.len() > 1 {
                    let track_nums: Vec<String> = state
                        .active_audio_tracks
                        .iter()
                        .map(|idx| (idx + 1).to_string())
                        .collect();
                    format!("🎛 Audio Mix: Tracks {}", track_nums.join("+"))
                } else {
                    let idx = state.selected_audio_track;
                    let track_title = state
                        .audio_tracks
                        .get(idx)
                        .map(|t| t.title.clone())
                        .unwrap_or_else(|| format!("Track {}", idx + 1));
                    if track_title.to_lowercase().starts_with("track") {
                        format!("🎛 {}", track_title)
                    } else {
                        format!("🎛 Track {}: {}", idx + 1, track_title)
                    }
                };
                state.osd_text = Some(mix_desc);
                state.osd_timer = 3.0;

                state.lookahead_queue.clear();
                state.lookahead_sample_buffer.clear();
                state.lookahead_timeline.fill(0.0);
                state.lookahead_buffer_start_time = play_pos;
                state.waveform_history.clear();
                state.seek_epoch += 1;
                seeked = true;
            }
        }
    }
    if let Some(track_idx) = state.audio_track_request.take()
        && state.audio_tracks.len() > 1
        && track_idx < state.audio_tracks.len()
        && (audio_source.get_active_audio_tracks() != vec![track_idx])
    {
        let play_pos = state.current_seconds;
        if audio_source.select_audio_track(track_idx).is_ok() {
            audio_source.set_position_seconds(play_pos);
            state.selected_audio_track = track_idx;
            state.active_audio_tracks = vec![track_idx];
            state.multi_track_mix_mode = false;
            let source_channels = audio_source.get_num_channels();
            state.source_channels = source_channels;
            state.is_native_atmos = audio_source.is_native_atmos();
            if state.hardware_channels <= 2
                || state.is_native_atmos
                || !crate::state::SurroundUpmixConfig::can_upmix(
                    source_channels,
                    state.hardware_channels,
                )
            {
                state.surround_upmix.enabled = false;
            } else if !state.surround_upmix.user_overridden {
                state.surround_upmix.enabled = !state.force_stereo_downmix
                    && !state.passthrough_enabled
                    && crate::state::SurroundUpmixConfig::should_enable_by_default(
                        source_channels,
                        state.hardware_channels,
                    );
            }
            state.num_channels = if state
                .surround_upmix
                .is_active_for(source_channels, state.hardware_channels)
            {
                state.hardware_channels.min(12)
            } else {
                audio_source.get_num_channels()
            };
            let ch_count = state.num_channels as usize;
            state.channel_vus.resize(ch_count, 0.0);
            state.peak_vus.resize(ch_count, 0.0);
            state.module_type = audio_source.get_type();
            state.bitrate = audio_source.get_bitrate();
            state.stats.audio_bitrate_kbps = state.bitrate;
            let track_title = state
                .audio_tracks
                .get(track_idx)
                .map(|t| t.title.clone())
                .unwrap_or_else(|| format!("Track {}", track_idx + 1));
            let display_title = if track_title.to_lowercase().starts_with("track") {
                format!("🎛 {}", track_title)
            } else {
                format!("🎛 Track {}: {}", track_idx + 1, track_title)
            };
            state.osd_text = Some(display_title);
            state.osd_timer = 3.0;

            state.lookahead_queue.clear();
            state.lookahead_sample_buffer.clear();
            state.lookahead_timeline.fill(0.0);
            state.lookahead_buffer_start_time = play_pos;
            state.waveform_history.clear();
            state.seek_epoch += 1;
            seeked = true;
        }
    }
    if let Some(pos) = state.seek_request.take() {
        audio_source.set_position_seconds(pos);
        state.current_seconds = pos;
        state.track_ended = false;
        state.seek_epoch += 1;
        state.lookahead_queue.clear();
        state.lookahead_sample_buffer.clear();
        state.lookahead_timeline.fill(0.0);
        state.lookahead_buffer_start_time = pos;
        state.waveform_history.clear();
        clear_video_packets();
        seeked = true;
    }
    if seeked {
        state.sync_rt_control();
    }
    seeked
}

pub(in crate::audio) fn decode_single_audio_chunk(
    audio_source: &mut dyn AudioSource,
    chunk: &mut AudioChunk,
    hardware_channels: usize,
    sample_rate: u32,
    chunk_frames: usize,
) -> (usize, f32, u32) {
    let chunk_start_seconds = audio_source.get_position_seconds();
    let decode_start = Instant::now();
    let frames_read = audio_source.read_frames(
        hardware_channels,
        sample_rate,
        &mut chunk.samples[..chunk_frames * hardware_channels],
    );
    let decode_elapsed = decode_start.elapsed().as_micros() as f32;

    chunk.valid_frames = frames_read;
    chunk.current_order = audio_source.get_current_order();
    chunk.current_row = audio_source.get_current_row();
    chunk.bpm = audio_source.get_tempo();
    chunk.speed = audio_source.get_speed();
    chunk.current_seconds = if audio_source.has_video_stream() && frames_read > 0 {
        (audio_source.get_position_seconds() - (frames_read as f64 / sample_rate.max(1) as f64))
            .max(0.0)
    } else {
        chunk_start_seconds
    };
    chunk.current_row_string.clear();
    chunk
        .current_row_string
        .push_str(&audio_source.get_current_row_string());
    chunk.tracker_channels = audio_source.get_tracker_channels();
    chunk.spatial_channels = audio_source.get_num_channels();
    chunk.track_ended = frames_read == 0;

    let mut left_peak = 0.0_f32;
    let mut right_peak = 0.0_f32;
    let mut clips = 0u32;
    for i in 0..frames_read {
        let l_val = chunk.samples[i * hardware_channels];
        left_peak = left_peak.max(l_val.abs());
        if l_val.abs() > 1.0001 {
            clips += 1;
        }

        if hardware_channels > 1 {
            let r_val = chunk.samples[i * hardware_channels + 1];
            right_peak = right_peak.max(r_val.abs());
            if r_val.abs() > 1.0001 {
                clips += 1;
            }
        } else {
            right_peak = left_peak;
        }
    }
    chunk.left_peak = left_peak;
    chunk.right_peak = right_peak;

    chunk.channel_vus.clear();
    if let Some(num_mod_channels) = chunk.tracker_channels {
        chunk.channel_vus.push(left_peak);
        for i in 0..num_mod_channels {
            chunk
                .channel_vus
                .push(audio_source.get_current_channel_vu_mono(i));
        }
        chunk.channel_vus.push(right_peak);
    } else {
        for i in 0..chunk.spatial_channels {
            chunk
                .channel_vus
                .push(audio_source.get_current_channel_vu_mono(i));
        }
    }

    (frames_read, decode_elapsed, clips)
}

#[inline]
pub(in crate::audio) fn compute_fft_mono_sample(frame_slice: &[f32], src_ch: usize) -> f32 {
    let ch_count = src_ch.min(frame_slice.len()).max(1);
    let mut mono = 0.0f32;
    for (c, &s) in frame_slice.iter().enumerate().take(ch_count) {
        let w = match c {
            0 | 1 => {
                if ch_count == 1 {
                    1.0
                } else {
                    0.5
                }
            }
            2 => std::f32::consts::FRAC_1_SQRT_2,
            _ => 0.25,
        };
        mono += s * w;
    }
    mono.clamp(-1.0, 1.0)
}

fn run_dummy(
    audio_source: Box<dyn AudioSource>,
    shared_state: Arc<Mutex<AppState>>,
    tx: Sender<DspMessage>,
    stream_recycle_rx: Receiver<DspMessage>,
    sample_rate: u32,
    window_size: usize,
    current_path: &str,
) -> Result<PlaybackHandle> {
    let stop_token = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let stop_token_clone = stop_token.clone();
    let hardware_channels = 2;
    let chunk_frames = 1024;
    let pool_size = ((sample_rate as usize * 8) / chunk_frames).clamp(384, 1024);

    let (ready_tx, mut ready_rx) = rtrb::RingBuffer::<AudioChunk>::new(pool_size);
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
        sample_rate,
        chunk_frames,
        pool_size,
        0,
        current_path,
        Some(shutdown_rx),
    );

    let shared_state_dummy = shared_state;

    let thread_handle = std::thread::spawn(move || {
        let _shutdown_guard = shutdown_tx;
        let mut fft_buffer: Vec<f32> = vec![0.0; window_size];
        let mut channel_fft_buffers: Vec<Vec<f32>> =
            vec![vec![0.0; window_size]; hardware_channels.max(12)];
        let mut fft_index = 0;

        let (mut was_paused, mut latest_seek_epoch, mut upmix_cfg) = {
            let state = shared_state_dummy.lock().unwrap_or_else(|e| e.into_inner());
            (state.is_paused, state.seek_epoch, state.surround_upmix)
        };
        let mut upmixer_dsp = SurroundUpmixerDsp::new(sample_rate);
        let mut upmix_peak_vus = [0.0f32; 12];

        while !stop_token_clone.load(std::sync::atomic::Ordering::Relaxed) {
            if let Ok(state) = shared_state_dummy.try_lock() {
                was_paused = state.is_paused;
                latest_seek_epoch = state.seek_epoch;
                upmix_cfg = state.surround_upmix;
            }
            flush_stale_ready_chunks(&mut ready_rx, &mut free_tx, latest_seek_epoch);

            if was_paused {
                if let Ok(mut state) = shared_state_dummy.try_lock() {
                    state.raw_channel_vus.fill(0.0);
                    state.raw_spectrum_data.fill(0.0);
                    state.gpu_spectrum_data.fill(0.0);
                }
                std::thread::sleep(std::time::Duration::from_millis(10));
                continue;
            }

            match pop_ready_with_timeout(
                &mut ready_rx,
                &mut free_tx,
                &stop_token_clone,
                latest_seek_epoch,
                std::time::Duration::from_millis(50),
            ) {
                Some(chunk) => {
                    if chunk.seek_epoch < latest_seek_epoch {
                        let _ = free_tx.push(chunk);
                        continue;
                    }
                    if chunk.track_ended
                        && let Ok(mut state) = shared_state_dummy.try_lock()
                    {
                        state.track_ended = true;
                    }

                    // Process chunk for FFT and VU levels (dummy device is 2ch stereo, so surround upmix is bypassed)
                    let to_copy = chunk.valid_frames;
                    let upmix_active =
                        upmix_cfg.is_active_for(chunk.spatial_channels, hardware_channels as i32);
                    if upmix_active {
                        upmixer_dsp.sync_config(&upmix_cfg, sample_rate);
                        upmix_peak_vus = [0.0f32; 12];
                        let src_ch = (chunk.spatial_channels as usize).max(1);
                        let active_ch = hardware_channels.min(12);
                        for i in 0..to_copy {
                            let frame_slice =
                                &chunk.samples[i * hardware_channels..(i + 1) * hardware_channels];
                            let out_channels = upmixer_dsp.process_multichannel_frame_for_hardware(
                                frame_slice,
                                src_ch,
                                &upmix_cfg,
                                hardware_channels,
                            );
                            for c in 0..active_ch {
                                let s = out_channels[c];
                                upmix_peak_vus[c] = upmix_peak_vus[c].max(s.abs());
                                channel_fft_buffers[c][fft_index] = s;
                            }
                            let mono = compute_fft_mono_sample(frame_slice, src_ch);
                            fft_buffer[fft_index] = mono;
                            fft_index = (fft_index + 1) % window_size;
                        }
                    } else {
                        for i in 0..to_copy {
                            let mut mono = 0.0;
                            for (c, buf) in channel_fft_buffers
                                .iter_mut()
                                .enumerate()
                                .take(hardware_channels)
                            {
                                let sample =
                                    chunk.samples[i * hardware_channels + c].clamp(-1.0, 1.0);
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
                                buf[fft_index] = sample;
                            }
                            fft_buffer[fft_index] = mono.clamp(-1.0, 1.0);
                            fft_index = (fft_index + 1) % window_size;
                        }
                    }

                    let (dsp_channels, vu_slice): (usize, &[f32]) = if upmix_active {
                        let active_ch = hardware_channels.min(12);
                        (active_ch, &upmix_peak_vus[..active_ch])
                    } else {
                        (
                            hardware_channels.min(chunk.channel_vus.len().max(1)),
                            &chunk.channel_vus,
                        )
                    };

                    if let Some(msg) = try_build_rt_dsp_message(
                        &stream_recycle_rx,
                        &fft_buffer,
                        &channel_fft_buffers,
                        fft_index,
                        window_size,
                        dsp_channels,
                        vu_slice,
                        chunk.current_order,
                        chunk.current_row,
                        chunk.bpm,
                        chunk.speed,
                        chunk.current_seconds,
                        &chunk.current_row_string,
                        chunk.seek_epoch,
                    ) {
                        let _ = tx.try_send(msg);
                    }

                    if let Ok(mut state) = shared_state_dummy.try_lock()
                        && chunk.seek_epoch == state.seek_epoch
                    {
                        state.current_seconds = chunk.current_seconds;
                    }

                    // Sleep to simulate the playback duration of this chunk
                    let chunk_duration_ms = (to_copy as f64 / sample_rate as f64 * 1000.0) as u64;
                    if chunk_duration_ms > 0 {
                        std::thread::sleep(std::time::Duration::from_millis(chunk_duration_ms));
                    }

                    let _ = free_tx.push(chunk);
                }
                None => {
                    std::thread::sleep(std::time::Duration::from_millis(10));
                }
            }
        }
    });

    Ok(PlaybackHandle::Dummy(Some(thread_handle), stop_token))
}

#[inline(always)]
pub(in crate::audio) fn copy_ring_buffer(dst: &mut [f32], src: &[f32], split_idx: usize) {
    let window_size = dst.len();
    let split = split_idx.min(window_size);
    let tail_len = window_size - split;
    dst[..tail_len].copy_from_slice(&src[split..window_size]);
    dst[tail_len..window_size].copy_from_slice(&src[..split]);
}

const RT_DSP_POOL_CAPACITY: usize = 40;
const RT_MAX_VUS_CAPACITY: usize = 144;
const RT_MAX_ROW_STRING_BYTES: usize = 4096;

pub(in crate::audio) fn allocate_rt_dsp_pool(
    window_size: usize,
    max_dsp_channels: usize,
) -> (Sender<DspMessage>, Receiver<DspMessage>) {
    let (tx, rx) = bounded::<DspMessage>(RT_DSP_POOL_CAPACITY);
    for _ in 0..RT_DSP_POOL_CAPACITY {
        let _ = tx.try_send(DspMessage {
            audio_data: vec![0.0; window_size],
            channel_vus: Vec::with_capacity(RT_MAX_VUS_CAPACITY),
            current_order: 0,
            current_row: 0,
            bpm: 0,
            speed: 0,
            current_seconds: 0.0,
            current_row_string: String::with_capacity(RT_MAX_ROW_STRING_BYTES),
            channel_audio_data: (0..max_dsp_channels)
                .map(|_| vec![0.0; window_size])
                .collect(),
            seek_epoch: 0,
        });
    }
    (tx, rx)
}

#[inline]
fn copy_slice_within_capacity(dst: &mut Vec<f32>, src: &[f32]) {
    dst.clear();
    let cap = dst.capacity();
    let n = src.len().min(cap);
    dst.extend_from_slice(&src[..n]);
}

#[inline]
fn copy_str_within_capacity(dst: &mut String, src: &str) {
    dst.clear();
    let cap = dst.capacity();
    let n = src.floor_char_boundary(src.len().min(cap));
    dst.push_str(&src[..n]);
}

#[allow(clippy::too_many_arguments)]
#[inline]
pub(in crate::audio) fn try_build_rt_dsp_message(
    recycle_rx: &Receiver<DspMessage>,
    fft_buffer: &[f32],
    channel_fft_buffers: &[Vec<f32>],
    fft_index: usize,
    window_size: usize,
    active_dsp_channels: usize,
    channel_vus: &[f32],
    current_order: i32,
    current_row: i32,
    bpm: i32,
    speed: i32,
    current_seconds: f64,
    current_row_string: &str,
    seek_epoch: u64,
) -> Option<DspMessage> {
    let mut msg = recycle_rx.try_recv().ok()?;
    if msg.audio_data.capacity() >= window_size {
        if msg.audio_data.len() != window_size {
            msg.audio_data.resize(window_size, 0.0);
        }
        copy_ring_buffer(&mut msg.audio_data, fft_buffer, fft_index);
    }

    let copy_ch = active_dsp_channels
        .min(msg.channel_audio_data.len())
        .min(channel_fft_buffers.len());
    for (idx, dst_ch) in msg.channel_audio_data.iter_mut().enumerate() {
        if idx < copy_ch {
            if dst_ch.capacity() >= window_size {
                if dst_ch.len() != window_size {
                    dst_ch.resize(window_size, 0.0);
                }
                copy_ring_buffer(dst_ch, &channel_fft_buffers[idx], fft_index);
            }
        } else {
            dst_ch.clear();
        }
    }

    copy_slice_within_capacity(&mut msg.channel_vus, channel_vus);
    msg.current_order = current_order;
    msg.current_row = current_row;
    msg.bpm = bpm;
    msg.speed = speed;
    msg.current_seconds = current_seconds;
    copy_str_within_capacity(&mut msg.current_row_string, current_row_string);
    msg.seek_epoch = seek_epoch;
    Some(msg)
}

pub(in crate::audio) struct StackLowercaseAsciiBuf {
    buf: [u8; 256],
    pub(in crate::audio) len: usize,
}

impl StackLowercaseAsciiBuf {
    #[inline]
    pub(in crate::audio) fn new() -> Self {
        Self {
            buf: [0u8; 256],
            len: 0,
        }
    }

    #[inline]
    pub(in crate::audio) fn contains_subslice(&self, needle: &[u8]) -> bool {
        !needle.is_empty()
            && self.len >= needle.len()
            && self.buf[..self.len]
                .windows(needle.len())
                .any(|w| w == needle)
    }
}

impl std::fmt::Write for StackLowercaseAsciiBuf {
    fn write_str(&mut self, s: &str) -> std::fmt::Result {
        let avail = self.buf.len().saturating_sub(self.len);
        let take = s.len().min(avail);
        for (dst, &b) in self.buf[self.len..self.len + take]
            .iter_mut()
            .zip(s.as_bytes().iter())
        {
            *dst = b.to_ascii_lowercase();
        }
        self.len += take;
        Ok(())
    }
}

#[inline]
fn is_recoverable_cpal_xrun(err: &cpal::Error) -> bool {
    use std::fmt::Write;
    let mut stack_buf = StackLowercaseAsciiBuf::new();
    let _ = write!(&mut stack_buf, "{}", err);
    stack_buf.contains_subslice(b"underrun") || stack_buf.contains_subslice(b"overrun")
}

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn run<T>(
    device: &cpal::Device,
    config: &cpal::StreamConfig,
    audio_source_opt: &mut Option<Box<dyn AudioSource>>,
    shared_state: Arc<Mutex<AppState>>,
    tx: Sender<DspMessage>,
    dsp_rx_guard: Receiver<DspMessage>,
    sample_rate: u32,
    _max_frequency: f32,
    window_size: usize,
    current_path: &str,
) -> Result<(
    cpal::Stream,
    Arc<std::sync::atomic::AtomicBool>,
    Sender<DspMessage>,
    CpalStreamKeepAlive,
)>
where
    T: cpal::Sample + cpal::FromSample<f32> + cpal::SizedSample,
{
    let stop_token = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let hardware_channels = config.channels as usize;

    let chunk_frames = 1024;
    let pool_size = ((sample_rate as usize * 8) / chunk_frames).clamp(384, 1024);

    let (ready_tx, ready_rx) = rtrb::RingBuffer::<AudioChunk>::new(pool_size);
    let (mut free_tx, free_rx) = rtrb::RingBuffer::<AudioChunk>::new(pool_size + 16);
    seed_audio_chunk_pool(&mut free_tx, pool_size, chunk_frames, hardware_channels);
    let (shutdown_tx, shutdown_rx) = bounded::<()>(1);

    let max_dsp_channels = hardware_channels.clamp(12, 32);
    let (stream_recycle_tx, stream_recycle_rx) =
        allocate_rt_dsp_pool(window_size, max_dsp_channels);
    let keep_alive = CpalStreamKeepAlive {
        _audio_shutdown_tx: Some(shutdown_tx),
        _dsp_rx_guard: Some(dsp_rx_guard),
        _dsp_recycle_rx_guard: Some(stream_recycle_rx.clone()),
    };

    let mut current_chunk: Option<AudioChunk> = None;
    let mut chunk_frame_pos = 0;

    let mut fft_buffer: Vec<f32> = vec![0.0; window_size];
    let mut channel_fft_buffers: Vec<Vec<f32>> =
        vec![vec![0.0; window_size]; hardware_channels.max(12)];
    let mut fft_index = 0;
    let dsp_send_interval = (sample_rate as usize / 120).max(1);
    let mut frames_since_last_dsp_send = dsp_send_interval;

    let mut last_channel_vus: Vec<f32> = Vec::with_capacity(RT_MAX_VUS_CAPACITY);
    let mut last_spatial_channels = 2usize;
    let mut last_current_order = 0;
    let mut last_current_row = 0;
    let mut last_bpm = 0;
    let mut last_speed = 0;
    let mut last_current_seconds = 0.0;
    let mut last_current_row_string: String = String::with_capacity(RT_MAX_ROW_STRING_BYTES);
    let mut last_seek_epoch = 0u64;
    let initial_src_ch = audio_source_opt
        .as_mut()
        .map(|s| s.get_num_channels())
        .unwrap_or(2);
    let (mut latest_seek_epoch, rt_control) = {
        let mut state = shared_state.lock().unwrap_or_else(|e| e.into_inner());
        if hardware_channels <= 2 {
            state.surround_upmix.enabled = false;
        } else if !state.surround_upmix.user_overridden {
            state.surround_upmix.enabled = !state.force_stereo_downmix
                && !state.passthrough_enabled
                && crate::state::SurroundUpmixConfig::should_enable_by_default(
                    initial_src_ch,
                    hardware_channels as i32,
                );
        }
        state.sync_rt_control();
        (state.seek_epoch, Arc::clone(&state.rt_control))
    };
    let mut upmixer_dsp = SurroundUpmixerDsp::new(sample_rate);
    let mut upmix_peak_vus = [0.0f32; 12];
    let startup_fade_frames = ((sample_rate as usize) * 35 / 1000).max(64);
    let mut startup_fade_pos = 0usize;

    let rt_control_cb = Arc::clone(&rt_control);
    let rt_control_err = rt_control;
    let mut ready_rx_cb = ready_rx;
    let mut free_tx_cb = free_tx;
    let tx_cb = tx;
    let stream_recycle_rx_cb = stream_recycle_rx;
    let stream_recycle_tx_cb = stream_recycle_tx.clone();

    let stream = device.build_output_stream(
        *config,
        move |data: &mut [T], _: &cpal::OutputCallbackInfo| {
            let was_paused = rt_control_cb.is_paused();
            let ctrl_epoch = rt_control_cb.seek_epoch();
            if ctrl_epoch > latest_seek_epoch {
                latest_seek_epoch = ctrl_epoch;
            }
            let need_all_channels =
                rt_control_cb.need_gpu_spectrum() || rt_control_cb.need_multichannel_raw();
            let mut upmix_cfg = rt_control_cb.load_upmix_config();
            if hardware_channels <= 2 {
                upmix_cfg.enabled = false;
            }

            if let Some(ref c) = current_chunk
                && c.seek_epoch < latest_seek_epoch
            {
                if let Some(stale) = current_chunk.take() {
                    let _ = free_tx_cb.push(stale);
                }
                chunk_frame_pos = 0;
            }
            flush_stale_ready_chunks(&mut ready_rx_cb, &mut free_tx_cb, latest_seek_epoch);

            if was_paused {
                for sample in data.iter_mut() {
                    *sample = T::from_sample(0.0);
                }
                return;
            }

            let upmix_active = upmix_cfg.is_active_for_hardware(hardware_channels as i32);
            if upmix_active {
                upmixer_dsp.sync_config(&upmix_cfg, sample_rate);
            }

            let frames_to_render = data.len() / hardware_channels;
            let mut frames_written = 0;
            let mut upmix_block_buf = [[0.0f32; 12]; 128];

            while frames_written < frames_to_render {
                if current_chunk.is_none() {
                    match ready_rx_cb.pop() {
                        Ok(chunk) => {
                            if chunk.seek_epoch < latest_seek_epoch {
                                let _ = free_tx_cb.push(chunk);
                                continue;
                            }
                            copy_slice_within_capacity(&mut last_channel_vus, &chunk.channel_vus);
                            last_spatial_channels = (chunk.spatial_channels as usize).max(1);
                            last_current_order = chunk.current_order;
                            last_current_row = chunk.current_row;
                            last_bpm = chunk.bpm;
                            last_speed = chunk.speed;
                            last_current_seconds = chunk.current_seconds;
                            copy_str_within_capacity(
                                &mut last_current_row_string,
                                &chunk.current_row_string,
                            );
                            last_seek_epoch = chunk.seek_epoch;
                            if chunk.seek_epoch > latest_seek_epoch {
                                latest_seek_epoch = chunk.seek_epoch;
                            }

                            if chunk.track_ended {
                                rt_control_cb.signal_track_ended();
                            }

                            current_chunk = Some(chunk);
                            chunk_frame_pos = 0;
                        }
                        Err(_) => {
                            for frame in data[frames_written * hardware_channels..]
                                .chunks_mut(hardware_channels)
                            {
                                for sample in frame.iter_mut() {
                                    *sample = T::from_sample(0.0);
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
                            let _ = free_tx_cb.push(c);
                        }
                        continue;
                    }

                    let to_copy = std::cmp::min(frames_available, frames_needed);

                    let src_ch = (chunk.spatial_channels as usize).max(1);
                    let target_upmix =
                        upmix_cfg.is_active_for(src_ch as i32, hardware_channels as i32);
                    if src_ch <= 2
                        && hardware_channels <= 12
                        && upmixer_dsp.is_fully_active(target_upmix)
                    {
                        let active_ch = hardware_channels;
                        let mut offset = 0usize;
                        while offset < to_copy {
                            let batch = (to_copy - offset).min(upmix_block_buf.len());
                            let in_start = (chunk_frame_pos + offset) * hardware_channels;
                            let in_end = in_start + batch * hardware_channels;
                            upmixer_dsp.process_interleaved_stereo_block(
                                &chunk.samples[in_start..in_end],
                                hardware_channels,
                                src_ch,
                                &mut upmix_block_buf[..batch],
                                &upmix_cfg,
                                hardware_channels,
                            );
                            for (i, out_channels) in upmix_block_buf.iter().enumerate().take(batch)
                            {
                                let src_frame_idx = chunk_frame_pos + offset + i;
                                let dst_frame_idx = frames_written + offset + i;
                                let fade_gain = if startup_fade_pos < startup_fade_frames {
                                    let t = startup_fade_pos as f32 / startup_fade_frames as f32;
                                    startup_fade_pos += 1;
                                    0.5 - 0.5 * (std::f32::consts::PI * t).cos()
                                } else {
                                    1.0
                                };
                                for (c, slot) in data[dst_frame_idx * hardware_channels
                                    ..(dst_frame_idx + 1) * hardware_channels]
                                    .iter_mut()
                                    .enumerate()
                                {
                                    let raw_s = if hardware_channels == 7 {
                                        match c {
                                            4 => out_channels[6],
                                            5 => out_channels[4],
                                            6 => out_channels[5],
                                            _ => out_channels[c],
                                        }
                                    } else if hardware_channels >= 8 {
                                        match c {
                                            0..=3 => out_channels[c],
                                            4 => out_channels[6],
                                            5 => out_channels[7],
                                            6 => out_channels[4],
                                            7 => out_channels[5],
                                            8..=11 => out_channels[c],
                                            _ => 0.0,
                                        }
                                    } else {
                                        out_channels[c]
                                    };
                                    let out_s = raw_s * fade_gain;
                                    *slot = T::from_sample(out_s.clamp(-1.0, 1.0));
                                }

                                for c in 0..active_ch {
                                    let s = out_channels[c] * fade_gain;
                                    upmix_peak_vus[c] = upmix_peak_vus[c].max(s.abs());
                                    if need_all_channels || c == 0 {
                                        channel_fft_buffers[c][fft_index] = s;
                                    }
                                }

                                let frame_slice = &chunk.samples[src_frame_idx * hardware_channels
                                    ..(src_frame_idx + 1) * hardware_channels];
                                let mono = compute_fft_mono_sample(frame_slice, src_ch) * fade_gain;
                                fft_buffer[fft_index] = mono.clamp(-1.0, 1.0);
                                fft_index = (fft_index + 1) % window_size;
                            }
                            offset += batch;
                        }
                    } else if upmixer_dsp.is_blending_or_active(target_upmix) {
                        let active_ch = hardware_channels.min(12);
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

                            for c in 0..hardware_channels {
                                let raw_s = if hardware_channels == 7 {
                                    // Map canonical 6.1 [0:FL, 1:FR, 2:FC, 3:LFE, 4:SL, 5:SR, 6:BC]
                                    // to physical WAVEFORMATEXTENSIBLE / ALSA 6.1 order
                                    // [0:FL, 1:FR, 2:FC, 3:LFE, 4:BC, 5:SL, 6:SR].
                                    match c {
                                        4 => out_channels[6],
                                        5 => out_channels[4],
                                        6 => out_channels[5],
                                        _ => out_channels[c],
                                    }
                                } else if (src_ch < 8 || hardware_channels > 8)
                                    && hardware_channels >= 8
                                {
                                    // Map canonical 7.1/7.1.x [4:SL, 5:SR, 6:RL, 7:RR] to
                                    // physical [4:BL, 5:BR, 6:SL, 7:SR].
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
                                data[dst_frame_idx * hardware_channels + c] =
                                    T::from_sample(out_s.clamp(-1.0, 1.0));
                            }

                            for c in 0..active_ch {
                                let s = out_channels[c] * fade_gain;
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

                            let mut mono = 0.0;
                            for c in 0..hardware_channels {
                                let sample = (chunk.samples[src_frame_idx * hardware_channels + c]
                                    * fade_gain)
                                    .clamp(-1.0, 1.0);
                                data[dst_frame_idx * hardware_channels + c] =
                                    T::from_sample(sample);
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

            frames_since_last_dsp_send += frames_written;
            if frames_since_last_dsp_send >= dsp_send_interval
                && frames_written > 0
                && last_seek_epoch >= latest_seek_epoch
            {
                frames_since_last_dsp_send = 0;
                let play_time =
                    last_current_seconds + (chunk_frame_pos as f64 / sample_rate as f64);
                let (dsp_channels, vu_slice): (usize, &[f32]) = if upmix_cfg
                    .is_active_for(last_spatial_channels as i32, hardware_channels as i32)
                {
                    let active_ch = hardware_channels.min(12);
                    (active_ch, &upmix_peak_vus[..active_ch])
                } else {
                    (
                        hardware_channels.min(32).min(last_channel_vus.len().max(1)),
                        &last_channel_vus,
                    )
                };
                if let Some(msg) = try_build_rt_dsp_message(
                    &stream_recycle_rx_cb,
                    &fft_buffer,
                    &channel_fft_buffers,
                    fft_index,
                    window_size,
                    if need_all_channels {
                        dsp_channels
                    } else {
                        dsp_channels.min(1)
                    },
                    vu_slice,
                    last_current_order,
                    last_current_row,
                    last_bpm,
                    last_speed,
                    play_time,
                    &last_current_row_string,
                    last_seek_epoch,
                ) && let Err(crossbeam_channel::TrySendError::Full(unsent)) = tx_cb.try_send(msg)
                {
                    let _ = stream_recycle_tx_cb.try_send(unsent);
                }
                if upmix_active {
                    upmix_peak_vus = [0.0f32; 12];
                }
            }
        },
        move |err| match err.kind() {
            cpal::ErrorKind::DeviceNotAvailable | cpal::ErrorKind::StreamInvalidated => {
                rt_control_err.signal_audio_device_lost();
            }
            cpal::ErrorKind::Xrun
            | cpal::ErrorKind::DeviceChanged
            | cpal::ErrorKind::RealtimeDenied => {}
            _ => {
                if !is_recoverable_cpal_xrun(&err) {
                    rt_control_err.signal_audio_device_lost();
                }
            }
        },
        None,
    )?;

    // Populate state and pre-buffer initial prime chunks BEFORE calling stream.play()
    // so the real-time audio callback never underruns or misses the initial upmix config lock.
    let mut audio_source = audio_source_opt
        .take()
        .ok_or_else(|| anyhow::anyhow!("No audio source available"))?;
    {
        let mut state = shared_state.lock().unwrap_or_else(|e| e.into_inner());
        populate_state_from_audio_source(
            &mut state,
            audio_source.as_mut(),
            config.channels as i32,
            config.sample_rate,
        );
    }

    spawn_media_decoder_threads(
        audio_source,
        shared_state,
        stop_token.clone(),
        ready_tx,
        free_rx,
        hardware_channels,
        sample_rate,
        chunk_frames,
        pool_size,
        4,
        current_path,
        Some(shutdown_rx),
    );

    if let Err(e) = stream.play().context("Failed to play stream") {
        stop_token.store(true, std::sync::atomic::Ordering::Relaxed);
        return Err(e);
    }

    Ok((stream, stop_token, stream_recycle_tx, keep_alive))
}

#[inline]
pub(crate) fn mic_sample_to_f32<T>(sample: T) -> f32
where
    T: cpal::Sample,
    f32: cpal::FromSample<T>,
{
    sample.to_sample::<f32>()
}

fn run_mic<T>(
    device: &cpal::Device,
    config: &cpal::StreamConfig,
    shared_state: Arc<Mutex<AppState>>,
    tx: Sender<DspMessage>,
    dsp_rx_guard: Receiver<DspMessage>,
    _sample_rate: u32,
) -> Result<(cpal::Stream, Sender<DspMessage>, CpalStreamKeepAlive)>
where
    T: cpal::Sample + cpal::SizedSample,
    f32: cpal::FromSample<T>,
{
    let channels = config.channels as usize;
    let sample_rate = config.sample_rate.max(1);
    let window_size = calculate_power_of_two_window_size(config.sample_rate);

    let max_dsp_channels = channels.clamp(1, 32);
    let (stream_recycle_tx, stream_recycle_rx) =
        allocate_rt_dsp_pool(window_size, max_dsp_channels);
    let keep_alive = CpalStreamKeepAlive {
        _audio_shutdown_tx: None,
        _dsp_rx_guard: Some(dsp_rx_guard),
        _dsp_recycle_rx_guard: Some(stream_recycle_rx.clone()),
    };

    let mut fft_buffer: Vec<f32> = vec![0.0; window_size];
    let mut channel_fft_buffers: Vec<Vec<f32>> = vec![vec![0.0; window_size]; channels];
    let mut channel_peaks: Vec<f32> = vec![0.0; channels.max(1)];
    let mut fft_index = 0;
    let dsp_send_interval = (config.sample_rate as usize / 120).max(1);
    let mut frames_since_last_dsp_send = dsp_send_interval;
    let mut captured_frames: u64 = 0;

    let rt_control = {
        let mut state = shared_state.lock().unwrap_or_else(|e| e.into_inner());
        state.sync_rt_control();
        Arc::clone(&state.rt_control)
    };
    let rt_control_cb = Arc::clone(&rt_control);
    let rt_control_err = rt_control;
    let stream_recycle_rx_cb = stream_recycle_rx;
    let stream_recycle_tx_cb = stream_recycle_tx.clone();

    let stream = device.build_input_stream(
        *config,
        move |data: &[T], _: &cpal::InputCallbackInfo| {
            if rt_control_cb.is_paused() {
                return;
            }
            let latest_seek_epoch = rt_control_cb.seek_epoch();
            let need_all_channels =
                rt_control_cb.need_gpu_spectrum() || rt_control_cb.need_multichannel_raw();

            channel_peaks.fill(0.0);
            let mut frames_written = 0;

            for frame in data.chunks_exact(channels.max(1)) {
                let left = mic_sample_to_f32(frame[0]);
                let right = if channels >= 2 {
                    mic_sample_to_f32(frame[1])
                } else {
                    left
                };

                let mono = (left + right) / 2.0;
                fft_buffer[fft_index] = mono;
                for c in 0..channels {
                    let s: f32 = if c < frame.len() {
                        mic_sample_to_f32(frame[c])
                    } else {
                        0.0
                    };
                    channel_peaks[c] = channel_peaks[c].max(s.abs());
                    if need_all_channels || c == 0 {
                        channel_fft_buffers[c][fft_index] = s;
                    }
                }
                fft_index = (fft_index + 1) % window_size;
                frames_written += 1;
            }

            captured_frames = captured_frames.wrapping_add(frames_written as u64);
            frames_since_last_dsp_send += frames_written;
            if frames_since_last_dsp_send >= dsp_send_interval {
                frames_since_last_dsp_send = 0;
                let vu_slice = &channel_peaks[..channels];
                let current_secs = captured_frames as f64 / sample_rate as f64;

                if let Some(msg) = try_build_rt_dsp_message(
                    &stream_recycle_rx_cb,
                    &fft_buffer,
                    &channel_fft_buffers,
                    fft_index,
                    window_size,
                    if need_all_channels {
                        channels.min(32)
                    } else {
                        channels.min(1)
                    },
                    vu_slice,
                    0,
                    0,
                    0,
                    0,
                    current_secs,
                    "",
                    latest_seek_epoch,
                ) && let Err(crossbeam_channel::TrySendError::Full(unsent)) = tx.try_send(msg)
                {
                    let _ = stream_recycle_tx_cb.try_send(unsent);
                }
            }
        },
        move |err| match err.kind() {
            cpal::ErrorKind::DeviceNotAvailable | cpal::ErrorKind::StreamInvalidated => {
                rt_control_err.signal_audio_device_lost();
            }
            cpal::ErrorKind::Xrun
            | cpal::ErrorKind::DeviceChanged
            | cpal::ErrorKind::RealtimeDenied => {}
            _ => {
                if !is_recoverable_cpal_xrun(&err) {
                    rt_control_err.signal_audio_device_lost();
                }
            }
        },
        None,
    )?;

    stream.play().context("Failed to play input stream")?;

    Ok((stream, stream_recycle_tx, keep_alive))
}
