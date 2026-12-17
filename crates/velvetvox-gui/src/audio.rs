use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use ringbuf::traits::{Consumer, Observer, Producer};
use velvetvox_core::audio_buf::{AudioRing, DriftResampler, JitterPull, LoopBuffer};
use velvetvox_core::dsp::DspChain;
use velvetvox_core::params::{
    DEFAULT_INPUT_HINT, DEFAULT_MONITOR_HINT, DEFAULT_OUTPUT_HINT, TARGET_SAMPLE_RATE,
};
use velvetvox_core::state::{SharedEngineState, SoundCheckMode};
use windows::Win32::Devices::FunctionDiscovery::PKEY_Device_FriendlyName;
use windows::Win32::Foundation::{CloseHandle, HANDLE, WAIT_OBJECT_0};
use windows::Win32::Media::Audio::{
    AUDCLNT_BUFFERFLAGS_SILENT, AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_EVENTCALLBACK,
    DEVICE_STATE_ACTIVE, EDataFlow, IAudioCaptureClient, IAudioClient3, IAudioRenderClient,
    IMMDevice, IMMDeviceEnumerator, MMDeviceEnumerator, WAVEFORMATEX, WAVEFORMATEXTENSIBLE,
    eCapture, eCommunications, eConsole, eRender,
};
use windows::Win32::Media::KernelStreaming::WAVE_FORMAT_EXTENSIBLE;
use windows::Win32::Media::Multimedia::{KSDATAFORMAT_SUBTYPE_IEEE_FLOAT, WAVE_FORMAT_IEEE_FLOAT};
use windows::Win32::System::Com::StructuredStorage::PropVariantClear;
use windows::Win32::System::Com::{
    CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree,
    CoUninitialize, STGM_READ,
};
use windows::Win32::System::Threading::{
    AvRevertMmThreadCharacteristics, AvSetMmThreadCharacteristicsW, CreateEventW,
    WaitForSingleObject,
};
use windows::core::w;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AudioDeviceInfo {
    pub id: String,
    pub name: String,
}

#[derive(Debug, Clone, Default)]
pub struct AudioDeviceInventory {
    pub inputs: Vec<AudioDeviceInfo>,
    pub outputs: Vec<AudioDeviceInfo>,
    pub active_input_name: String,
    pub active_output_name: String,
    pub active_monitor_name: String,
    pub input_sample_rate: u32,
    pub output_sample_rate: u32,
    pub vb_cable_present: bool,
}

#[derive(Debug, Clone)]
pub struct DeviceSelection {
    pub input_name: Option<String>,
    pub output_name: Option<String>,
    pub monitor_name: Option<String>,
}

struct ComGuard;

impl ComGuard {
    fn init() -> Self {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        }
        Self
    }
}

impl Drop for ComGuard {
    fn drop(&mut self) {
        unsafe {
            CoUninitialize();
        }
    }
}

struct EventGuard(HANDLE);

impl EventGuard {
    fn new() -> Option<Self> {
        let h = unsafe { CreateEventW(None, false, false, None).ok()? };
        Some(Self(h))
    }
}

impl Drop for EventGuard {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}

struct MmcssGuard(HANDLE);

impl MmcssGuard {
    fn boost() -> Option<Self> {
        let mut task_idx = 0_u32;
        let h = unsafe { AvSetMmThreadCharacteristicsW(w!("Pro Audio"), &mut task_idx).ok()? };
        Some(Self(h))
    }
}

impl Drop for MmcssGuard {
    fn drop(&mut self) {
        unsafe {
            let _ = AvRevertMmThreadCharacteristics(self.0);
        }
    }
}

struct MixFormatGuard(*mut WAVEFORMATEX);

impl Drop for MixFormatGuard {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                CoTaskMemFree(Some(self.0.cast()));
            }
        }
    }
}

#[derive(Clone, Copy)]
struct StreamFormat {
    sample_rate: u32,
    channels: u16,
    bits_per_sample: u16,
    is_float: bool,
}

fn parse_wave_format(ptr: *const WAVEFORMATEX) -> StreamFormat {
    unsafe {
        let wf = &*ptr;
        let is_float = if wf.wFormatTag == WAVE_FORMAT_IEEE_FLOAT as u16 {
            true
        } else if wf.wFormatTag == WAVE_FORMAT_EXTENSIBLE as u16 {
            let ext = &*ptr.cast::<WAVEFORMATEXTENSIBLE>();
            let subformat = std::ptr::addr_of!(ext.SubFormat).read_unaligned();
            subformat == KSDATAFORMAT_SUBTYPE_IEEE_FLOAT
        } else {
            false
        };
        StreamFormat {
            sample_rate: wf.nSamplesPerSec,
            channels: wf.nChannels,
            bits_per_sample: wf.wBitsPerSample,
            is_float,
        }
    }
}

fn read_device_info(dev: &IMMDevice) -> Option<AudioDeviceInfo> {
    unsafe {
        let id_pwstr = dev.GetId().ok()?;
        let id = id_pwstr.to_string().unwrap_or_default();
        CoTaskMemFree(Some(id_pwstr.as_ptr().cast()));

        let store = dev.OpenPropertyStore(STGM_READ).ok()?;
        let mut prop = store.GetValue(&PKEY_Device_FriendlyName).ok()?;
        let name = prop.to_string();
        let _ = PropVariantClear(&mut prop);

        if id.is_empty() || name.is_empty() {
            None
        } else {
            Some(AudioDeviceInfo { id, name })
        }
    }
}

pub fn list_devices(flow: EDataFlow) -> Vec<AudioDeviceInfo> {
    let _com = ComGuard::init();
    unsafe {
        let Ok(enumerator): Result<IMMDeviceEnumerator, _> =
            CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)
        else {
            return Vec::new();
        };
        let Ok(collection) = enumerator.EnumAudioEndpoints(flow, DEVICE_STATE_ACTIVE) else {
            return Vec::new();
        };
        let Ok(count) = collection.GetCount() else {
            return Vec::new();
        };
        let mut out = Vec::with_capacity(count as usize);
        for i in 0..count {
            if let Ok(dev) = collection.Item(i)
                && let Some(info) = read_device_info(&dev)
            {
                out.push(info);
            }
        }
        out
    }
}

fn find_device(
    enumerator: &IMMDeviceEnumerator,
    flow: EDataFlow,
    preferred: Option<&str>,
    fallback_hints: &[&str],
    allow_system_default: bool,
) -> Option<(IMMDevice, AudioDeviceInfo)> {
    unsafe {
        let collection = enumerator
            .EnumAudioEndpoints(flow, DEVICE_STATE_ACTIVE)
            .ok()?;
        let count = collection.GetCount().ok()?;
        let mut entries = Vec::with_capacity(count as usize);
        for i in 0..count {
            if let Ok(dev) = collection.Item(i)
                && let Some(info) = read_device_info(&dev)
            {
                entries.push((dev, info));
            }
        }

        if let Some(pref) = preferred.filter(|s| !s.is_empty()) {
            if let Some(found) = entries.iter().find(|(_, info)| info.name == pref) {
                return Some((found.0.clone(), found.1.clone()));
            }
            if let Some(found) = entries
                .iter()
                .find(|(_, info)| info.name.to_lowercase().contains(&pref.to_lowercase()))
            {
                return Some((found.0.clone(), found.1.clone()));
            }
        }

        for hint in fallback_hints {
            let hint_lower = hint.to_lowercase();
            if let Some(found) = entries
                .iter()
                .find(|(_, info)| info.name.to_lowercase().contains(&hint_lower))
            {
                return Some((found.0.clone(), found.1.clone()));
            }
        }

        if allow_system_default {
            let role = if flow == eCapture {
                eCommunications
            } else {
                eConsole
            };
            if let Ok(dev) = enumerator.GetDefaultAudioEndpoint(flow, role)
                && let Some(info) = read_device_info(&dev)
            {
                return Some((dev, info));
            }
        }

        None
    }
}

/// Avoid sub-5 ms or 1-frame-fundamental virtual engine periods (e.g. VB-Cable 128 frames)
/// that starve under scheduling jitter; fall back to the endpoint's default period.
fn select_shared_period(default_period: u32, fundamental_period: u32, min_period: u32) -> u32 {
    if min_period >= 240 && fundamental_period >= 64 {
        min_period
    } else {
        default_period.max(min_period)
    }
}

fn open_low_latency_client(
    device: &IMMDevice,
    event_handle: HANDLE,
) -> Option<(IAudioClient3, StreamFormat, u32)> {
    unsafe {
        let client: IAudioClient3 = device.Activate(CLSCTX_ALL, None).ok()?;
        let mix_ptr = client.GetMixFormat().ok()?;
        let _guard = MixFormatGuard(mix_ptr);
        let fmt = parse_wave_format(mix_ptr);

        let mut default_period = 0_u32;
        let mut fundamental_period = 0_u32;
        let mut min_period = 0_u32;
        let mut max_period = 0_u32;

        let shared_ok = if client
            .GetSharedModeEnginePeriod(
                mix_ptr,
                &mut default_period,
                &mut fundamental_period,
                &mut min_period,
                &mut max_period,
            )
            .is_ok()
            && min_period > 0
        {
            let period = select_shared_period(default_period, fundamental_period, min_period);
            client
                .InitializeSharedAudioStream(
                    AUDCLNT_STREAMFLAGS_EVENTCALLBACK,
                    period,
                    mix_ptr,
                    None,
                )
                .is_ok()
        } else {
            false
        };

        if !shared_ok
            && client
                .Initialize(
                    AUDCLNT_SHAREMODE_SHARED,
                    AUDCLNT_STREAMFLAGS_EVENTCALLBACK,
                    100_000, // 10ms fallback for drivers without IAudioClient3 shared period
                    0,
                    mix_ptr,
                    None,
                )
                .is_err()
        {
            return None;
        }

        if client.SetEventHandle(event_handle).is_err() {
            return None;
        }

        let buf_frames = client.GetBufferSize().ok()?;
        Some((client, fmt, buf_frames))
    }
}

pub struct AudioEngine {
    stop: Arc<AtomicBool>,
    generation: Arc<AtomicU64>,
    selection: Arc<Mutex<DeviceSelection>>,
    inventory: Arc<Mutex<AudioDeviceInventory>>,
    handles: Vec<JoinHandle<()>>,
}

impl AudioEngine {
    pub fn start(state: Arc<SharedEngineState>, initial_sel: DeviceSelection) -> Self {
        let stop = Arc::new(AtomicBool::new(false));
        let generation = Arc::new(AtomicU64::new(1));
        let selection = Arc::new(Mutex::new(initial_sel));
        let inventory = Arc::new(Mutex::new(AudioDeviceInventory::default()));

        let (cap_prod, cap_cons) = AudioRing::split(16_384);
        let (mon_prod, mon_cons) = AudioRing::split(16_384);

        let cap_handle = {
            let stop = Arc::clone(&stop);
            let generation = Arc::clone(&generation);
            let selection = Arc::clone(&selection);
            let inventory = Arc::clone(&inventory);
            let state = Arc::clone(&state);
            thread::Builder::new()
                .name("velvetvox-capture".into())
                .spawn(move || {
                    capture_loop(stop, generation, selection, inventory, state, cap_prod);
                })
                .expect("spawn capture thread")
        };

        let ren_handle = {
            let stop = Arc::clone(&stop);
            let generation = Arc::clone(&generation);
            let selection = Arc::clone(&selection);
            let inventory = Arc::clone(&inventory);
            let state = Arc::clone(&state);
            thread::Builder::new()
                .name("velvetvox-render".into())
                .spawn(move || {
                    render_loop(
                        stop, generation, selection, inventory, state, cap_cons, mon_prod,
                    );
                })
                .expect("spawn render thread")
        };

        let mon_handle = {
            let stop = Arc::clone(&stop);
            let generation = Arc::clone(&generation);
            let selection = Arc::clone(&selection);
            let inventory = Arc::clone(&inventory);
            let state = Arc::clone(&state);
            thread::Builder::new()
                .name("velvetvox-monitor".into())
                .spawn(move || {
                    monitor_loop(stop, generation, selection, inventory, state, mon_cons);
                })
                .expect("spawn monitor thread")
        };

        Self {
            stop,
            generation,
            selection,
            inventory,
            handles: vec![cap_handle, ren_handle, mon_handle],
        }
    }

    pub fn update_selection(&self, sel: DeviceSelection) {
        if let Ok(mut guard) = self.selection.lock() {
            *guard = sel;
        }
        self.generation.fetch_add(1, Ordering::Relaxed);
    }

    pub fn refresh_devices(&self) {
        self.generation.fetch_add(1, Ordering::Relaxed);
    }

    pub fn inventory(&self) -> AudioDeviceInventory {
        self.inventory.lock().map(|g| g.clone()).unwrap_or_default()
    }
}

impl Drop for AudioEngine {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        for h in self.handles.drain(..) {
            let _ = h.join();
        }
    }
}

const RING_TARGET_SAMPLES: usize = 960; // 20 ms @ 48 kHz jitter margin (covers 10 ms capture packets)
const RING_MAX_SAMPLES: usize = 2_400; // 50 ms @ 48 kHz ceiling

#[inline]
fn prime_silence(ren_client: &IAudioRenderClient, frames: u32, fmt: StreamFormat) {
    if let Ok(buf) = unsafe { ren_client.GetBuffer(frames) } {
        for i in 0..frames as usize {
            write_duplicated_mono(buf, i, 0.0, fmt);
        }
        let _ = unsafe { ren_client.ReleaseBuffer(frames, 0) };
    }
}

#[inline]
fn read_sample(data: *const u8, frame: usize, ch: usize, fmt: StreamFormat) -> f32 {
    let channels = usize::from(fmt.channels.max(1));
    let c = ch.min(channels - 1);
    let idx = frame * channels + c;
    unsafe {
        if fmt.is_float && fmt.bits_per_sample == 32 {
            *data.cast::<f32>().add(idx)
        } else if !fmt.is_float && fmt.bits_per_sample == 16 {
            let v = *data.cast::<i16>().add(idx);
            f32::from(v) / 32_768.0
        } else if !fmt.is_float && fmt.bits_per_sample == 32 {
            let v = *data.cast::<i32>().add(idx);
            (v as f64 / 2_147_483_648.0) as f32
        } else {
            0.0
        }
    }
}

#[inline]
fn write_duplicated_mono(data: *mut u8, frame: usize, val: f32, fmt: StreamFormat) {
    let channels = usize::from(fmt.channels.max(1));
    let base = frame * channels;
    unsafe {
        if fmt.is_float && fmt.bits_per_sample == 32 {
            let dst = data.cast::<f32>();
            for c in 0..channels {
                *dst.add(base + c) = val;
            }
        } else if !fmt.is_float && fmt.bits_per_sample == 16 {
            let dst = data.cast::<i16>();
            let q = (val.clamp(-1.0, 1.0) * 32_767.0) as i16;
            for c in 0..channels {
                *dst.add(base + c) = q;
            }
        } else if !fmt.is_float && fmt.bits_per_sample == 32 {
            let dst = data.cast::<i32>();
            let q = (f64::from(val.clamp(-1.0, 1.0)) * 2_147_483_647.0) as i32;
            for c in 0..channels {
                *dst.add(base + c) = q;
            }
        }
    }
}

fn capture_loop(
    stop: Arc<AtomicBool>,
    generation: Arc<AtomicU64>,
    selection: Arc<Mutex<DeviceSelection>>,
    inventory: Arc<Mutex<AudioDeviceInventory>>,
    state: Arc<SharedEngineState>,
    mut cap_prod: ringbuf::HeapProd<f32>,
) {
    let _com = ComGuard::init();
    let _mmcss = MmcssGuard::boost();
    let mut scratch = [0.0_f32; 4096];
    let mut resampler = DriftResampler::new(TARGET_SAMPLE_RATE, TARGET_SAMPLE_RATE);

    while !stop.load(Ordering::Relaxed) {
        let gen_now = generation.load(Ordering::Relaxed);
        let inputs = list_devices(eCapture);
        let outputs = list_devices(eRender);
        let vb_present = outputs.iter().any(|d| {
            let low = d.name.to_lowercase();
            low.contains("cable input") || low.contains("vb-audio virtual cable")
        });

        let pref_input = selection.lock().ok().and_then(|s| s.input_name.clone());

        let enumerator: Option<IMMDeviceEnumerator> =
            unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).ok() };
        let Some(enumerator) = enumerator else {
            thread::sleep(Duration::from_millis(500));
            continue;
        };

        let Some((device, info)) = find_device(
            &enumerator,
            eCapture,
            pref_input.as_deref(),
            &[DEFAULT_INPUT_HINT],
            true,
        ) else {
            state.connected.store(false, Ordering::Relaxed);
            thread::sleep(Duration::from_millis(500));
            continue;
        };

        let Some(event) = EventGuard::new() else {
            thread::sleep(Duration::from_millis(500));
            continue;
        };
        let Some((client, fmt, _buf_frames)) = open_low_latency_client(&device, event.0) else {
            state.connected.store(false, Ordering::Relaxed);
            thread::sleep(Duration::from_millis(500));
            continue;
        };

        let Ok(cap_client) = (unsafe { client.GetService::<IAudioCaptureClient>() }) else {
            thread::sleep(Duration::from_millis(500));
            continue;
        };

        if let Ok(mut inv) = inventory.lock() {
            inv.inputs = inputs;
            inv.outputs = outputs;
            inv.active_input_name = info.name;
            inv.input_sample_rate = fmt.sample_rate;
            inv.vb_cable_present = vb_present;
        }

        resampler.reset();
        resampler.set_input_rate(fmt.sample_rate);
        if unsafe { client.Start() }.is_err() {
            thread::sleep(Duration::from_millis(500));
            continue;
        }
        state.connected.store(true, Ordering::Relaxed);

        let mut last_packet = Instant::now();
        while !stop.load(Ordering::Relaxed) && generation.load(Ordering::Relaxed) == gen_now {
            let wait = unsafe { WaitForSingleObject(event.0, 250) };
            if wait != WAIT_OBJECT_0 {
                if last_packet.elapsed() > Duration::from_millis(1500) {
                    break;
                }
                continue;
            }

            let mut failed = false;
            loop {
                let next_len = match unsafe { cap_client.GetNextPacketSize() } {
                    Ok(n) => n,
                    Err(_) => {
                        failed = true;
                        break;
                    }
                };
                if next_len == 0 {
                    break;
                }

                let mut data_ptr = std::ptr::null_mut();
                let mut num_frames = 0_u32;
                let mut flags = 0_u32;
                if unsafe {
                    cap_client.GetBuffer(&mut data_ptr, &mut num_frames, &mut flags, None, None)
                }
                .is_err()
                {
                    failed = true;
                    break;
                }

                last_packet = Instant::now();
                let ch = usize::from(state.input_channel.load(Ordering::Relaxed));
                let frames = num_frames as usize;
                let silent = (flags & (AUDCLNT_BUFFERFLAGS_SILENT.0 as u32)) != 0;

                resampler.update_drift(cap_prod.occupied_len(), RING_TARGET_SAMPLES);
                let mut offset = 0;
                while offset < frames {
                    let chunk = (frames - offset).min(scratch.len());
                    if silent {
                        scratch[..chunk].fill(0.0);
                    } else {
                        for (i, dst) in scratch.iter_mut().enumerate().take(chunk) {
                            *dst = read_sample(data_ptr, offset + i, ch, fmt);
                        }
                    }
                    resampler.push_resampled(&scratch[..chunk], &mut cap_prod);
                    offset += chunk;
                }

                if unsafe { cap_client.ReleaseBuffer(num_frames) }.is_err() {
                    failed = true;
                    break;
                }
            }

            if failed {
                break;
            }
        }

        let _ = unsafe { client.Stop() };
        state.connected.store(false, Ordering::Relaxed);
        if !stop.load(Ordering::Relaxed) {
            thread::sleep(Duration::from_millis(250));
        }
    }
}

fn write_render_frames(
    ren_client: &IAudioRenderClient,
    samples: &[f32],
    send_live: bool,
    fmt: StreamFormat,
) -> bool {
    let Ok(dst) = (unsafe { ren_client.GetBuffer(samples.len() as u32) }) else {
        return false;
    };
    if send_live {
        for (i, &s) in samples.iter().enumerate() {
            write_duplicated_mono(dst, i, s, fmt);
        }
    } else {
        for i in 0..samples.len() {
            write_duplicated_mono(dst, i, 0.0, fmt);
        }
    }
    unsafe { ren_client.ReleaseBuffer(samples.len() as u32, 0) }.is_ok()
}

fn render_loop(
    stop: Arc<AtomicBool>,
    generation: Arc<AtomicU64>,
    selection: Arc<Mutex<DeviceSelection>>,
    inventory: Arc<Mutex<AudioDeviceInventory>>,
    state: Arc<SharedEngineState>,
    mut cap_cons: ringbuf::HeapCons<f32>,
    mut mon_prod: ringbuf::HeapProd<f32>,
) {
    let _com = ComGuard::init();
    let _mmcss = MmcssGuard::boost();

    let mut dsp = DspChain::new(TARGET_SAMPLE_RATE as f32);
    let mut loop_buf = LoopBuffer::new();
    let mut prev_sc = SoundCheckMode::Off;
    let mut cap_pull = JitterPull::new(RING_TARGET_SAMPLES, RING_MAX_SAMPLES);
    let mut mono_buf = [0.0_f32; 4096];

    while !stop.load(Ordering::Relaxed) {
        let gen_now = generation.load(Ordering::Relaxed);
        let pref_out = selection.lock().ok().and_then(|s| s.output_name.clone());

        let enumerator: Option<IMMDeviceEnumerator> =
            unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).ok() };
        let Some(enumerator) = enumerator else {
            thread::sleep(Duration::from_millis(500));
            continue;
        };

        let found = find_device(
            &enumerator,
            eRender,
            pref_out.as_deref(),
            &[
                DEFAULT_OUTPUT_HINT,
                "Динамики (VB-Audio Virtual Cable)",
                "VB-Audio Virtual Cable",
            ],
            false,
        );

        let Some((device, info)) = found else {
            // Virtual cable not available yet: drain capture and keep meters + Sound Check alive!
            if let Ok(mut inv) = inventory.lock() {
                inv.active_output_name = "Виртуальный выход не найден".into();
                inv.output_sample_rate = 0;
            }
            let block = 480; // 10ms @ 48kHz
            while !stop.load(Ordering::Relaxed) && generation.load(Ordering::Relaxed) == gen_now {
                process_render_block(
                    &state,
                    &mut dsp,
                    &mut loop_buf,
                    &mut prev_sc,
                    &mut cap_cons,
                    &mut cap_pull,
                    &mut mon_prod,
                    &mut mono_buf[..block],
                    10.0,
                );
                thread::sleep(Duration::from_millis(10));
            }
            continue;
        };

        let Some(event) = EventGuard::new() else {
            thread::sleep(Duration::from_millis(500));
            continue;
        };
        let Some((client, fmt, buf_frames)) = open_low_latency_client(&device, event.0) else {
            thread::sleep(Duration::from_millis(500));
            continue;
        };
        let Ok(ren_client) = (unsafe { client.GetService::<IAudioRenderClient>() }) else {
            thread::sleep(Duration::from_millis(500));
            continue;
        };

        if let Ok(mut inv) = inventory.lock() {
            inv.active_output_name = info.name;
            inv.output_sample_rate = fmt.sample_rate;
        }

        prime_silence(&ren_client, buf_frames, fmt);
        cap_pull.reset();

        if unsafe { client.Start() }.is_err() {
            thread::sleep(Duration::from_millis(500));
            continue;
        }

        let mut resampler = DriftResampler::new(TARGET_SAMPLE_RATE, fmt.sample_rate);
        let mut out_tmp = [0.0_f32; 2048];

        while !stop.load(Ordering::Relaxed) && generation.load(Ordering::Relaxed) == gen_now {
            let wait = unsafe { WaitForSingleObject(event.0, 250) };
            if wait != WAIT_OBJECT_0 {
                continue;
            }

            let padding = match unsafe { client.GetCurrentPadding() } {
                Ok(p) => p,
                Err(_) => break,
            };
            let avail = buf_frames.saturating_sub(padding) as usize;
            if avail == 0 {
                continue;
            }
            let frames = avail.min(out_tmp.len());
            let latency_ms = (buf_frames as f32 / fmt.sample_rate.max(1) as f32) * 1000.0 * 2.0;

            if fmt.sample_rate == TARGET_SAMPLE_RATE {
                let send_live = process_render_block(
                    &state,
                    &mut dsp,
                    &mut loop_buf,
                    &mut prev_sc,
                    &mut cap_cons,
                    &mut cap_pull,
                    &mut mon_prod,
                    &mut mono_buf[..frames],
                    latency_ms,
                );
                if !write_render_frames(&ren_client, &mono_buf[..frames], send_live, fmt) {
                    break;
                }
            } else {
                // Rare non-48kHz render endpoint fallback
                let need_48k = resampler.needed_input(frames).min(mono_buf.len());
                let send_live = if need_48k > 0 {
                    process_render_block(
                        &state,
                        &mut dsp,
                        &mut loop_buf,
                        &mut prev_sc,
                        &mut cap_cons,
                        &mut cap_pull,
                        &mut mon_prod,
                        &mut mono_buf[..need_48k],
                        latency_ms,
                    )
                } else {
                    !state.muted.load(Ordering::Relaxed)
                        && !matches!(
                            state.soundcheck(),
                            SoundCheckMode::LoopRecord | SoundCheckMode::LoopPlay
                        )
                };
                resampler.resample_exact(&mono_buf[..need_48k], &mut out_tmp[..frames]);
                if !write_render_frames(&ren_client, &out_tmp[..frames], send_live, fmt) {
                    break;
                }
            }
        }

        let _ = unsafe { client.Stop() };
        if !stop.load(Ordering::Relaxed) {
            thread::sleep(Duration::from_millis(250));
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn process_render_block(
    state: &SharedEngineState,
    dsp: &mut DspChain,
    loop_buf: &mut LoopBuffer,
    prev_sc: &mut SoundCheckMode,
    cap_cons: &mut ringbuf::HeapCons<f32>,
    cap_pull: &mut JitterPull,
    mon_prod: &mut ringbuf::HeapProd<f32>,
    mono_buf: &mut [f32],
    latency_ms: f32,
) -> bool {
    if state.loop_clear_requested.swap(false, Ordering::Relaxed) {
        loop_buf.clear();
    }

    let mut sc = state.soundcheck();
    if sc != *prev_sc {
        match sc {
            SoundCheckMode::LoopRecord => loop_buf.start_record(),
            SoundCheckMode::LoopPlay => loop_buf.start_play(),
            _ => {}
        }
        *prev_sc = sc;
    }

    let cap_live = cap_pull.pull(cap_cons, mono_buf);

    match sc {
        SoundCheckMode::LoopRecord => {
            if cap_live && loop_buf.push_record(mono_buf) {
                loop_buf.start_play();
                state.set_soundcheck(SoundCheckMode::LoopPlay);
                sc = SoundCheckMode::LoopPlay;
                *prev_sc = SoundCheckMode::LoopPlay;
            }
        }
        SoundCheckMode::LoopPlay => {
            loop_buf.read_loop(mono_buf);
        }
        _ => {}
    }

    let params = state.dsp.load();
    let bypass = state.bypass.load(Ordering::Relaxed);
    let muted = state.muted.load(Ordering::Relaxed);

    dsp.process_block(mono_buf, &params, bypass);

    if matches!(sc, SoundCheckMode::Sidetone | SoundCheckMode::LoopPlay) {
        let _ = mon_prod.push_slice(mono_buf);
    }

    let prog = loop_buf.progress(sc == SoundCheckMode::LoopRecord);
    state.store_meters(&dsp.snapshot_meters(latency_ms, prog, loop_buf.has_audio()));

    // Do not leak test loops into VB-Cable call output
    !muted && !matches!(sc, SoundCheckMode::LoopRecord | SoundCheckMode::LoopPlay)
}

fn monitor_loop(
    stop: Arc<AtomicBool>,
    generation: Arc<AtomicU64>,
    selection: Arc<Mutex<DeviceSelection>>,
    inventory: Arc<Mutex<AudioDeviceInventory>>,
    state: Arc<SharedEngineState>,
    mut mon_cons: ringbuf::HeapCons<f32>,
) {
    let _com = ComGuard::init();
    let _mmcss = MmcssGuard::boost();
    let mut mono_buf = [0.0_f32; 2048];
    let mut pull_tmp = [0.0_f32; 4096];

    while !stop.load(Ordering::Relaxed) {
        let sc = state.soundcheck();
        if !matches!(sc, SoundCheckMode::Sidetone | SoundCheckMode::LoopPlay) {
            state.monitor_connected.store(false, Ordering::Relaxed);
            // Drain stale samples
            let occ = mon_cons.occupied_len();
            if occ > 0 {
                let _ = mon_cons.skip(occ);
            }
            thread::sleep(Duration::from_millis(15));
            continue;
        }

        let gen_now = generation.load(Ordering::Relaxed);
        let pref_mon = selection.lock().ok().and_then(|s| s.monitor_name.clone());
        let enumerator: Option<IMMDeviceEnumerator> =
            unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).ok() };
        let Some(enumerator) = enumerator else {
            thread::sleep(Duration::from_millis(300));
            continue;
        };

        let Some((device, info)) = find_device(
            &enumerator,
            eRender,
            pref_mon.as_deref(),
            &[DEFAULT_MONITOR_HINT],
            true,
        ) else {
            state.monitor_connected.store(false, Ordering::Relaxed);
            thread::sleep(Duration::from_millis(300));
            continue;
        };

        let Some(event) = EventGuard::new() else {
            thread::sleep(Duration::from_millis(300));
            continue;
        };
        let Some((client, fmt, buf_frames)) = open_low_latency_client(&device, event.0) else {
            state.monitor_connected.store(false, Ordering::Relaxed);
            thread::sleep(Duration::from_millis(300));
            continue;
        };
        let Ok(ren_client) = (unsafe { client.GetService::<IAudioRenderClient>() }) else {
            thread::sleep(Duration::from_millis(300));
            continue;
        };

        if let Ok(mut inv) = inventory.lock() {
            inv.active_monitor_name = info.name;
        }

        prime_silence(&ren_client, buf_frames, fmt);
        if unsafe { client.Start() }.is_err() {
            thread::sleep(Duration::from_millis(300));
            continue;
        }
        state.monitor_connected.store(true, Ordering::Relaxed);

        // Drop samples queued while WASAPI monitor device was opening
        let occ = mon_cons.occupied_len();
        if occ > RING_TARGET_SAMPLES {
            let _ = mon_cons.skip(occ - RING_TARGET_SAMPLES);
        }

        let mut mon_pull = JitterPull::new(RING_TARGET_SAMPLES, RING_MAX_SAMPLES);
        let mut resampler = DriftResampler::new(TARGET_SAMPLE_RATE, fmt.sample_rate);

        while !stop.load(Ordering::Relaxed)
            && generation.load(Ordering::Relaxed) == gen_now
            && matches!(
                state.soundcheck(),
                SoundCheckMode::Sidetone | SoundCheckMode::LoopPlay
            )
        {
            let wait = unsafe { WaitForSingleObject(event.0, 200) };
            if wait != WAIT_OBJECT_0 {
                continue;
            }
            let padding = match unsafe { client.GetCurrentPadding() } {
                Ok(p) => p,
                Err(_) => break,
            };
            let frames = (buf_frames.saturating_sub(padding) as usize).min(mono_buf.len());
            if frames == 0 {
                continue;
            }

            let occ = mon_cons.occupied_len();
            resampler.update_drift(occ, RING_TARGET_SAMPLES);
            let need = resampler.needed_input(frames).min(pull_tmp.len());
            let _ = mon_pull.pull(&mut mon_cons, &mut pull_tmp[..need]);
            resampler.resample_exact(&pull_tmp[..need], &mut mono_buf[..frames]);

            if !write_render_frames(&ren_client, &mono_buf[..frames], true, fmt) {
                break;
            }
        }

        let _ = unsafe { client.Stop() };
        state.monitor_connected.store(false, Ordering::Relaxed);
    }
}

#[cfg(test)]
mod tests {
    use super::select_shared_period;

    #[test]
    fn shared_period_avoids_tiny_virtual_periods() {
        // VB-Cable reports default=480, fundamental=1, min=128 (2.67 ms) -> pick 480 (10 ms)
        assert_eq!(select_shared_period(480, 1, 128), 480);
        // Focusrite reports default=441, fundamental=441, min=441 -> keeps 441
        assert_eq!(select_shared_period(441, 441, 441), 441);
        // Real 5 ms hardware driver stays at low latency
        assert_eq!(select_shared_period(480, 240, 240), 240);
    }
}
