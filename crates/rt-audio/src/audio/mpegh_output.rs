use super::*;
use crate::state::AppState;
use anyhow::{Context, Result};
use crossbeam_channel::bounded;
use std::sync::{Arc, Mutex};

pub(super) fn run_linux_pipewire_mpegh_714(
    audio_source_opt: &mut Option<Box<dyn AudioSource>>,
    shared_state: Arc<Mutex<AppState>>,
    file_path: &str,
) -> Result<PlaybackHandle> {
    use std::io::Write;

    let mut mpegh_encoder = crate::mpegh::Mpegh714Encoder::new(4, true)?;
    let mut child = std::process::Command::new("pw-play")
        .arg("--properties=node.passthrough=true")
        .arg("-f")
        .arg("s16")
        .arg("-r")
        .arg("192000")
        .arg("-c")
        .arg("2")
        .arg("--raw")
        .arg("-")
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .context("Failed to spawn pw-play for MPEG-H 3D Audio 7.1.4 passthrough")?;

    std::thread::sleep(std::time::Duration::from_millis(80));
    if let Ok(Some(status)) = child.try_wait() {
        return Err(anyhow::anyhow!(
            "pw-play exited immediately with status: {}",
            status
        ));
    }

    let mut pw_stdin = child
        .stdin
        .take()
        .ok_or_else(|| anyhow::anyhow!("Failed to open pw-play stdin"))?;

    let mut audio_source = audio_source_opt
        .take()
        .ok_or_else(|| anyhow::anyhow!("No audio source available"))?;

    let sample_rate = crate::mpegh::MPEGH_SAMPLE_RATE;
    let hardware_channels = 12usize;
    let max_frequency = {
        let mut state = shared_state.lock().unwrap_or_else(|e| e.into_inner());
        populate_state_from_audio_source(
            &mut state,
            audio_source.as_mut(),
            hardware_channels as i32,
            sample_rate,
        );
        state.stats.mpegh_bitstream_active = true;
        state.stats.mpegh_carrier_info = "PipeWire IEC 61937-13 MPEG-H (2ch @ 192 kHz)".to_string();
        state.max_frequency
    };

    let (tx, rx) = bounded::<DspMessage>(32);
    let window_size = calculate_power_of_two_window_size(sample_rate);
    let (stream_recycle_tx, stream_recycle_rx) = allocate_rt_dsp_pool(window_size, 12);
    spawn_dsp_thread_with_recycle(
        rx,
        shared_state.clone(),
        sample_rate,
        max_frequency,
        window_size,
        Some(stream_recycle_tx),
    );

    let stop_token = Arc::new(std::sync::atomic::AtomicBool::new(false));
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
        4,
        file_path,
        Some(shutdown_rx),
    );

    let stop_token_thread = stop_token.clone();
    let shared_state_thread = shared_state;
    let thread_handle = std::thread::spawn(move || {
        let _shutdown_guard = shutdown_tx;
        let mut fft_buffer = vec![0.0f32; window_size];
        let mut channel_fft_buffers = vec![vec![0.0f32; window_size]; 12];
        let mut fft_index = 0usize;
        let mut upmixer_dsp = SurroundUpmixerDsp::new(sample_rate);
        let mut upmix_peak_vus = [0.0f32; 12];
        let (mut latest_seek_epoch, rt_control_thread) = {
            let mut s = shared_state_thread
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            s.sync_rt_control();
            (s.seek_epoch, Arc::clone(&s.rt_control))
        };
        let mut iec_byte_queue: std::collections::VecDeque<u8> =
            std::collections::VecDeque::with_capacity(65536);
        let mut fatal_pipe_err = false;

        while !stop_token_thread.load(std::sync::atomic::Ordering::Relaxed) {
            let is_paused = rt_control_thread.is_paused();
            let ctrl_epoch = rt_control_thread.seek_epoch();
            if ctrl_epoch > latest_seek_epoch {
                latest_seek_epoch = ctrl_epoch;
                iec_byte_queue.clear();
                mpegh_encoder.clear_accumulator();
            }
            flush_stale_ready_chunks(&mut ready_rx, &mut free_tx, latest_seek_epoch);
            let upmix_cfg = rt_control_thread.load_upmix_config();

            if is_paused {
                fft_buffer.fill(0.0);
                for ch_buf in &mut channel_fft_buffers {
                    ch_buf.fill(0.0);
                }
                std::thread::sleep(std::time::Duration::from_millis(20));
                continue;
            }

            match pop_ready_with_timeout(
                &mut ready_rx,
                &mut free_tx,
                &stop_token_thread,
                latest_seek_epoch,
                std::time::Duration::from_millis(25),
            ) {
                Some(chunk) => {
                    if chunk.seek_epoch < latest_seek_epoch {
                        let _ = free_tx.push(chunk);
                        continue;
                    }
                    if chunk.seek_epoch > latest_seek_epoch {
                        latest_seek_epoch = chunk.seek_epoch;
                    }
                    if chunk.track_ended {
                        rt_control_thread.signal_track_ended();
                    }

                    let upmix_active = upmix_cfg.is_active_for_hardware(12);
                    if upmix_active {
                        upmixer_dsp.sync_config(&upmix_cfg, sample_rate);
                    }
                    let need_all_channels = rt_control_thread.need_gpu_spectrum()
                        || rt_control_thread.need_multichannel_raw();
                    let src_ch = (chunk.spatial_channels as usize).max(1);
                    let target_upmix = upmix_active && src_ch < 12;
                    let use_upmixer =
                        upmixer_dsp.is_blending_or_active(target_upmix) && src_ch < 12;

                    for i in 0..chunk.valid_frames {
                        let frame_slice = &chunk.samples[i * 12..(i + 1) * 12];
                        if use_upmixer {
                            let out_channels = upmixer_dsp
                                .process_multichannel_frame_for_hardware_blended(
                                    frame_slice,
                                    src_ch,
                                    &upmix_cfg,
                                    12,
                                    target_upmix,
                                );
                            for (c, &raw_s) in out_channels.iter().enumerate() {
                                let s = raw_s.clamp(-1.0, 1.0);
                                upmix_peak_vus[c] = upmix_peak_vus[c].max(s.abs());
                                if need_all_channels || c == 0 {
                                    channel_fft_buffers[c][fft_index] = s;
                                }
                            }
                            let mono = compute_fft_mono_sample(frame_slice, src_ch);
                            fft_buffer[fft_index] = mono;
                            fft_index = (fft_index + 1) % window_size;

                            if let Ok(true) = mpegh_encoder
                                .push_rusttracker_714_frame(&out_channels, &mut iec_byte_queue)
                            {
                                let (s1, s2) = iec_byte_queue.as_slices();
                                if pw_stdin.write_all(s1).is_err()
                                    || pw_stdin.write_all(s2).is_err()
                                {
                                    fatal_pipe_err = true;
                                    break;
                                }
                                iec_byte_queue.clear();
                            }
                        } else {
                            let mut rt_frame = [0.0f32; 12];
                            for (dst, &src) in rt_frame.iter_mut().zip(&frame_slice[..12]) {
                                *dst = src.clamp(-1.0, 1.0);
                            }
                            if src_ch >= 8 {
                                rt_frame.swap(4, 6);
                                rt_frame.swap(5, 7);
                            }
                            let mut mono = 0.0f32;
                            for (c, &s) in rt_frame.iter().enumerate() {
                                let ch_weight = match c {
                                    0 | 1 => 0.5,
                                    2 => std::f32::consts::FRAC_1_SQRT_2,
                                    _ => 0.25,
                                };
                                mono += s * ch_weight;
                                if need_all_channels || c == 0 {
                                    channel_fft_buffers[c][fft_index] = s;
                                }
                            }
                            fft_buffer[fft_index] = mono.clamp(-1.0, 1.0);
                            fft_index = (fft_index + 1) % window_size;

                            if let Ok(true) = mpegh_encoder
                                .push_rusttracker_714_frame(&rt_frame, &mut iec_byte_queue)
                            {
                                let (s1, s2) = iec_byte_queue.as_slices();
                                if pw_stdin.write_all(s1).is_err()
                                    || pw_stdin.write_all(s2).is_err()
                                {
                                    fatal_pipe_err = true;
                                    break;
                                }
                                iec_byte_queue.clear();
                            }
                        }
                    }

                    if fatal_pipe_err {
                        let _ = free_tx.push(chunk);
                        rt_control_thread.signal_audio_device_lost();
                        break;
                    }

                    let (dsp_channels, vu_slice): (usize, &[f32]) = if upmix_active && src_ch < 12 {
                        (12, &upmix_peak_vus)
                    } else {
                        (12.min(chunk.channel_vus.len().max(1)), &chunk.channel_vus)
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
                    upmix_peak_vus = [0.0f32; 12];
                    let _ = free_tx.push(chunk);
                }
                None => {
                    if ready_rx.is_abandoned() {
                        break;
                    }
                    continue;
                }
            }
        }

        drop(pw_stdin);
        let _ = child.kill();
        let _ = child.wait();
    });

    Ok(PlaybackHandle::Dummy(Some(thread_handle), stop_token))
}
