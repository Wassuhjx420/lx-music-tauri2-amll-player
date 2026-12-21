//! Windows WASAPI 独占模式（exclusive mode）事件驱动输出流。
//!
//! 设计要点：
//! - 所有 COM 对象（`IMMDeviceEnumerator` / `IMMDevice` / `IAudioClient` /
//!   `IAudioRenderClient`）都在专用的 `wasapi-exclusive-out` 线程内创建、使用并释放，
//!   避免跨线程 COM 套间（STA/MTA）亲和性问题。
//! - 打开阶段完成完整的硬件格式协商：采样率优先 `preferred_sample_rate`，
//!   再依次回退 `[48000, 44100, 96000, 88200, 192000]`；每个采样率依次尝试
//!   `F32 -> I32 -> I24In32 -> I16`（双声道 `WAVEFORMATEXTENSIBLE`）。
//! - 处理 `AUDCLNT_E_BUFFER_SIZE_NOT_ALIGNED`：按 MSDN 规范读取实际缓冲帧数，
//!   重新计算对齐周期并重新激活 `IAudioClient` 再初始化。
//! - 初始处于暂停状态（与 cpal 行为一致），等待上层调用 [`WasapiExclusiveStream::play`]。
//! - `Drop` 时通知后台线程退出并 `join()`，确保释放独占锁、关闭事件句柄并调用
//!   `CoUninitialize`。

/// 独占模式输出样本格式（统一为双声道立体声）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExclusiveSampleFormat {
    /// 32 位 IEEE 浮点。
    F32,
    /// 32 位有符号整数。
    I32,
    /// 24 位有效位打包在 32 位容器高 24 位（低 8 位为 0）。
    I24In32,
    /// 16 位有符号整数。
    I16,
}

impl ExclusiveSampleFormat {
    const ALL: [Self; 4] = [Self::F32, Self::I32, Self::I24In32, Self::I16];

    fn bytes_per_sample(self) -> u16 {
        match self {
            Self::F32 | Self::I32 | Self::I24In32 => 4,
            Self::I16 => 2,
        }
    }

    fn container_bits(self) -> u16 {
        self.bytes_per_sample() * 8
    }

    fn valid_bits(self) -> u16 {
        match self {
            Self::F32 | Self::I32 => 32,
            Self::I24In32 => 24,
            Self::I16 => 16,
        }
    }

    fn is_float(self) -> bool {
        matches!(self, Self::F32)
    }

    fn label(self) -> &'static str {
        match self {
            Self::F32 => "f32",
            Self::I32 => "i32",
            Self::I24In32 => "i24in32",
            Self::I16 => "i16",
        }
    }
}

/// 构造候选采样率列表：期望采样率（若在 `44100..=192000` 合法范围内）置顶，
/// 随后去重追加常见标准采样率 `[48000, 44100, 96000, 88200, 192000]`。
pub fn build_candidate_rates(preferred: u32) -> Vec<u32> {
    let mut rates = Vec::with_capacity(6);
    if (44100..=192000).contains(&preferred) {
        rates.push(preferred);
    }
    for rate in [48000, 44100, 96000, 88200, 192000] {
        if !rates.contains(&rate) {
            rates.push(rate);
        }
    }
    rates
}

/// 按 MSDN 公式计算对齐后的独占缓冲周期（100ns 单位）。
pub fn calc_aligned_hns(frames: u32, sample_rate: u32) -> i64 {
    if sample_rate == 0 {
        return 0;
    }
    ((10_000_000.0 * frames as f64 / sample_rate as f64) + 0.5) as i64
}

#[inline]
fn clamp_sample(sample: f32) -> f32 {
    if sample.is_nan() {
        0.0
    } else {
        sample.clamp(-1.0, 1.0)
    }
}

/// 将交错立体声 `f32` 样本量化并写入目标字节缓冲。
///
/// - `src_f32` 与 `dst_bytes` 按各自的样本尺寸配对转换，长度不足的尾部忽略；
/// - 输入先夹紧到 `[-1.0, 1.0]`（NaN 视为 0.0），不会产生整数溢出；
/// - `I24In32` 采用 24 位有效位左对齐到 32 位容器高 24 位、低 8 位清零。
pub fn write_converted_samples(src_f32: &[f32], dst_bytes: &mut [u8], fmt: ExclusiveSampleFormat) {
    match fmt {
        ExclusiveSampleFormat::F32 => {
            for (dst, &s) in dst_bytes.chunks_exact_mut(4).zip(src_f32.iter()) {
                dst.copy_from_slice(&clamp_sample(s).to_le_bytes());
            }
        }
        ExclusiveSampleFormat::I32 => {
            for (dst, &s) in dst_bytes.chunks_exact_mut(4).zip(src_f32.iter()) {
                let q = (clamp_sample(s) as f64 * 2_147_483_647.0).round() as i32;
                dst.copy_from_slice(&q.to_le_bytes());
            }
        }
        ExclusiveSampleFormat::I24In32 => {
            for (dst, &s) in dst_bytes.chunks_exact_mut(4).zip(src_f32.iter()) {
                let q = (clamp_sample(s) as f64 * 8_388_607.0).round() as i32;
                let shifted = q << 8;
                dst.copy_from_slice(&shifted.to_le_bytes());
            }
        }
        ExclusiveSampleFormat::I16 => {
            for (dst, &s) in dst_bytes.chunks_exact_mut(2).zip(src_f32.iter()) {
                let q = (clamp_sample(s) as f64 * 32_767.0).round() as i16;
                dst.copy_from_slice(&q.to_le_bytes());
            }
        }
    }
}

// ============================================================================
// Windows 实现
// ============================================================================

#[cfg(windows)]
mod imp {
    use super::{build_candidate_rates, calc_aligned_hns, write_converted_samples, ExclusiveSampleFormat};

    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::mpsc;
    use std::sync::Arc;
    use std::thread::{self, JoinHandle};

    use windows::core::{Error as WinError, IUnknown, PCWSTR};
    use windows::Win32::Devices::FunctionDiscovery::PKEY_Device_FriendlyName;
    use windows::Win32::Foundation::{
        CloseHandle, HANDLE, WAIT_FAILED, WAIT_OBJECT_0, WAIT_TIMEOUT,
    };
    use windows::Win32::Media::Audio::{
        eConsole, eRender, IAudioClient, IAudioRenderClient, IMMDevice, IMMDeviceCollection,
        IMMDeviceEnumerator, WAVEFORMATEX, WAVEFORMATEXTENSIBLE, WAVEFORMATEXTENSIBLE_0,
        AUDCLNT_E_BUFFER_SIZE_NOT_ALIGNED, AUDCLNT_E_DEVICE_INVALIDATED, AUDCLNT_E_DEVICE_IN_USE,
        AUDCLNT_E_EXCLUSIVE_MODE_NOT_ALLOWED, AUDCLNT_E_SERVICE_NOT_RUNNING,
        AUDCLNT_SHAREMODE_EXCLUSIVE, AUDCLNT_STREAMFLAGS_EVENTCALLBACK, DEVICE_STATE_ACTIVE,
        MMDeviceEnumerator,
    };
    use windows::Win32::Media::KernelStreaming::{
        KSDATAFORMAT_SUBTYPE_PCM, SPEAKER_FRONT_LEFT, SPEAKER_FRONT_RIGHT, WAVE_FORMAT_EXTENSIBLE,
    };
    use windows::Win32::Media::Multimedia::KSDATAFORMAT_SUBTYPE_IEEE_FLOAT;
    use windows::Win32::System::Com::StructuredStorage::{
        PropVariantClear, PropVariantToStringAlloc, PROPVARIANT,
    };
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, CLSCTX_ALL,
        COINIT_MULTITHREADED, STGM_READ,
    };
    use windows::Win32::System::Threading::{
        CreateEventW, GetCurrentThread, SetEvent, SetThreadPriority, WaitForMultipleObjects,
        THREAD_PRIORITY_TIME_CRITICAL,
    };

    const CHANNELS: u16 = 2;
    const CHANNEL_MASK_STEREO: u32 = SPEAKER_FRONT_LEFT | SPEAKER_FRONT_RIGHT;
    const MIN_EXCLUSIVE_PERIOD_HNS: i64 = 100_000; // 10 ms

    fn win_err(op: &str, err: &WinError) -> String {
        format!("{op}: {err} (0x{:08X})", err.code().0 as u32)
    }

    /// COM 套间守卫：线程入口 `CoInitializeEx`，退出时 `CoUninitialize`。
    struct ComGuard;

    impl ComGuard {
        fn init() -> Result<Self, String> {
            let hr = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
            if hr.is_ok() {
                Ok(Self)
            } else {
                Err(format!(
                    "CoInitializeEx failed: 0x{:08X} ({})",
                    hr.0 as u32,
                    hr.message()
                ))
            }
        }
    }

    impl Drop for ComGuard {
        fn drop(&mut self) {
            unsafe { CoUninitialize() };
        }
    }

    /// 线程内事件句柄守卫。
    struct EventHandle(HANDLE);

    impl EventHandle {
        fn create() -> Result<Self, String> {
            unsafe { CreateEventW(None, false, false, PCWSTR::null()) }
                .map(Self)
                .map_err(|e| win_err("CreateEventW", &e))
        }
    }

    impl Drop for EventHandle {
        fn drop(&mut self) {
            unsafe {
                let _ = CloseHandle(self.0);
            }
        }
    }

    /// 控制事件句柄（跨线程共享，故手工实现 Send/Sync；关闭发生在 `join()` 之后）。
    struct ControlEvent(HANDLE);

    // SAFETY: `SetEvent` 可在任意线程调用；句柄仅在最后一个 `Arc<StreamControl>`
    // 释放时（此时后台线程已退出）由 `CloseHandle` 关闭。
    unsafe impl Send for ControlEvent {}
    unsafe impl Sync for ControlEvent {}

    impl Drop for ControlEvent {
        fn drop(&mut self) {
            unsafe {
                let _ = CloseHandle(self.0);
            }
        }
    }

    struct StreamControl {
        running: AtomicBool,
        want_play: AtomicBool,
        control_event: ControlEvent,
    }

    impl StreamControl {
        fn signal(&self) {
            if !self.control_event.0 .0.is_null() {
                unsafe {
                    let _ = SetEvent(self.control_event.0);
                }
            }
        }
    }

    pub struct WasapiExclusiveStream {
        control: Arc<StreamControl>,
        thread: Option<JoinHandle<()>>,
    }

    impl WasapiExclusiveStream {
        pub fn open<F, E>(
            device_id_or_label: &str,
            preferred_sample_rate: u32,
            fill_stereo_f32: F,
            on_invalidated: E,
        ) -> Result<(Self, u32), String>
        where
            F: FnMut(&mut [f32]) + Send + 'static,
            E: FnMut(String) + Send + 'static,
        {
            let control_event = unsafe { CreateEventW(None, false, false, PCWSTR::null()) }
                .map(ControlEvent)
                .map_err(|e| win_err("CreateEventW(control)", &e))?;
            let control = Arc::new(StreamControl {
                running: AtomicBool::new(true),
                want_play: AtomicBool::new(false),
                control_event,
            });
            let (ready_tx, ready_rx) = mpsc::sync_channel::<Result<u32, String>>(1);
            let target = device_id_or_label.to_string();
            let thread_control = Arc::clone(&control);

            let join = thread::Builder::new()
                .name("wasapi-exclusive-out".to_string())
                .spawn(move || {
                    run_thread(
                        target,
                        preferred_sample_rate,
                        thread_control,
                        fill_stereo_f32,
                        on_invalidated,
                        ready_tx,
                    );
                })
                .map_err(|e| format!("spawn wasapi-exclusive-out thread failed: {e}"))?;

            match ready_rx.recv() {
                Ok(Ok(sample_rate)) => Ok((
                    Self {
                        control,
                        thread: Some(join),
                    },
                    sample_rate,
                )),
                Ok(Err(err)) => {
                    control.running.store(false, Ordering::Release);
                    let _ = join.join();
                    Err(err)
                }
                Err(_) => {
                    control.running.store(false, Ordering::Release);
                    let _ = join.join();
                    Err("wasapi-exclusive-out thread exited before reporting ready".to_string())
                }
            }
        }

        pub fn play(&self) -> Result<(), String> {
            if !self.control.running.load(Ordering::Acquire) {
                return Err("WASAPI exclusive stream is no longer running".to_string());
            }
            self.control.want_play.store(true, Ordering::Release);
            self.control.signal();
            Ok(())
        }

        pub fn pause(&self) -> Result<(), String> {
            self.control.want_play.store(false, Ordering::Release);
            self.control.signal();
            Ok(())
        }
    }

    impl Drop for WasapiExclusiveStream {
        fn drop(&mut self) {
            self.control.running.store(false, Ordering::Release);
            self.control.want_play.store(false, Ordering::Release);
            self.control.signal();
            if let Some(handle) = self.thread.take() {
                let _ = handle.join();
            }
        }
    }

    /// 后台实时线程入口：所有 COM 对象均在本线程创建与释放。
    fn run_thread<F, E>(
        device_id_or_label: String,
        preferred_sample_rate: u32,
        control: Arc<StreamControl>,
        mut fill: F,
        mut on_invalidated: E,
        ready_tx: mpsc::SyncSender<Result<u32, String>>,
    ) where
        F: FnMut(&mut [f32]) + Send + 'static,
        E: FnMut(String) + Send + 'static,
    {
        let _com = match ComGuard::init() {
            Ok(guard) => guard,
            Err(err) => {
                let _ = ready_tx.send(Err(err));
                return;
            }
        };

        // 提升线程优先级（失败不致命）。
        unsafe {
            let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_TIME_CRITICAL);
        }

        let render_event = match EventHandle::create() {
            Ok(handle) => handle,
            Err(err) => {
                let _ = ready_tx.send(Err(err));
                return;
            }
        };

        let (audio_client, render_client, format, sample_rate) =
            match setup_stream(&device_id_or_label, preferred_sample_rate, render_event.0) {
                Ok(v) => v,
                Err(err) => {
                    let _ = ready_tx.send(Err(err));
                    return;
                }
            };

        if ready_tx.send(Ok(sample_rate)).is_err() {
            return;
        }

        let mut started = false;
        let mut scratch: Vec<f32> = Vec::new();
        let control_handle = control.control_event.0;

        while control.running.load(Ordering::Acquire) {
            let want_play = control.want_play.load(Ordering::Acquire);

            if want_play && !started {
                match unsafe { audio_client.Start() } {
                    Ok(()) => started = true,
                    Err(e) => {
                        control.running.store(false, Ordering::Release);
                        on_invalidated(win_err("Start", &e));
                        break;
                    }
                }
            } else if !want_play && started {
                let stop_result = unsafe { audio_client.Stop() };
                let _ = unsafe { audio_client.Reset() };
                started = false;
                if let Err(e) = stop_result {
                    if e.code() == AUDCLNT_E_DEVICE_INVALIDATED {
                        control.running.store(false, Ordering::Release);
                        on_invalidated(win_err("Stop", &e));
                        break;
                    }
                }
            }

            // 等待渲染事件或控制事件（100ms 超时兜底，保证 running 变化可被感知）。
            let handles = [render_event.0, control_handle];
            let wait = unsafe { WaitForMultipleObjects(&handles, false, 100) };
            if wait == WAIT_TIMEOUT {
                continue;
            }
            if wait == WAIT_FAILED {
                control.running.store(false, Ordering::Release);
                on_invalidated("WaitForMultipleObjects failed while waiting for render event".to_string());
                break;
            }
            if wait.0 == WAIT_OBJECT_0.0 + 1 {
                // 控制事件：回到循环顶部重新评估 play/pause 状态。
                continue;
            }
            if wait.0 != WAIT_OBJECT_0.0 {
                continue;
            }
            if !control.want_play.load(Ordering::Acquire) {
                continue;
            }

            match render_one_buffer(
                &audio_client,
                &render_client,
                format,
                &mut scratch,
                &mut fill,
            ) {
                Ok(()) => {}
                Err(msg) => {
                    control.running.store(false, Ordering::Release);
                    on_invalidated(msg);
                    break;
                }
            }
        }

        if started {
            let _ = unsafe { audio_client.Stop() };
        }
        // 离开作用域时按逆序释放：render_client -> audio_client -> render_event -> ComGuard。
    }

    /// 选择输出设备（`"default"` / 空串表示默认设备；否则按友好名或设备 ID 匹配）。
    fn pick_device(enumerator: &IMMDeviceEnumerator, target: &str) -> Result<IMMDevice, String> {
        if target == "default" || target.is_empty() {
            return unsafe { enumerator.GetDefaultAudioEndpoint(eRender, eConsole) }
                .map_err(|e| win_err("GetDefaultAudioEndpoint", &e));
        }

        let collection: IMMDeviceCollection =
            unsafe { enumerator.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE) }
                .map_err(|e| win_err("EnumAudioEndpoints", &e))?;
        let count = unsafe { collection.GetCount() }.map_err(|e| win_err("GetCount", &e))?;
        let mut prefix_fallback: Option<IMMDevice> = None;

        for index in 0..count {
            let device = match unsafe { collection.Item(index) } {
                Ok(d) => d,
                Err(_) => continue,
            };
            let id = device_id(&device);
            let label = device_friendly_name(&device);
            if label == target || id == target {
                return Ok(device);
            }
            if prefix_fallback.is_none()
                && !label.is_empty()
                && (label.contains(target) || target.contains(&label))
            {
                prefix_fallback = Some(device);
            }
        }
        if let Some(device) = prefix_fallback {
            return Ok(device);
        }

        unsafe { enumerator.GetDefaultAudioEndpoint(eRender, eConsole) }
            .map_err(|e| win_err("GetDefaultAudioEndpoint", &e))
    }

    fn device_id(device: &IMMDevice) -> String {
        unsafe {
            match device.GetId() {
                Ok(pwstr) => {
                    let id = pwstr.to_string().unwrap_or_default();
                    CoTaskMemFree(Some(pwstr.0 as *const core::ffi::c_void));
                    id
                }
                Err(_) => String::new(),
            }
        }
    }

    fn device_friendly_name(device: &IMMDevice) -> String {
        unsafe {
            let store = match device.OpenPropertyStore(STGM_READ) {
                Ok(s) => s,
                Err(_) => return String::new(),
            };
            let mut value: PROPVARIANT = match store.GetValue(&PKEY_Device_FriendlyName) {
                Ok(v) => v,
                Err(_) => return String::new(),
            };
            let name = match PropVariantToStringAlloc(&value) {
                Ok(pwstr) => {
                    let s = pwstr.to_string().unwrap_or_default();
                    CoTaskMemFree(Some(pwstr.0 as *const core::ffi::c_void));
                    s
                }
                Err(_) => String::new(),
            };
            let _ = PropVariantClear(&mut value);
            name
        }
    }

    /// 构造双声道立体声 `WAVEFORMATEXTENSIBLE`。
    fn build_wave_format(sample_rate: u32, fmt: ExclusiveSampleFormat) -> WAVEFORMATEXTENSIBLE {
        let container_bits = fmt.container_bits();
        let block_align = CHANNELS * container_bits / 8;
        let sub_format = if fmt.is_float() {
            KSDATAFORMAT_SUBTYPE_IEEE_FLOAT
        } else {
            KSDATAFORMAT_SUBTYPE_PCM
        };
        WAVEFORMATEXTENSIBLE {
            Format: WAVEFORMATEX {
                wFormatTag: WAVE_FORMAT_EXTENSIBLE as u16,
                nChannels: CHANNELS,
                nSamplesPerSec: sample_rate,
                nAvgBytesPerSec: sample_rate * block_align as u32,
                nBlockAlign: block_align,
                wBitsPerSample: container_bits,
                cbSize: 22,
            },
            Samples: WAVEFORMATEXTENSIBLE_0 {
                wValidBitsPerSample: fmt.valid_bits(),
            },
            dwChannelMask: CHANNEL_MASK_STEREO,
            SubFormat: sub_format,
        }
    }

    fn is_fatal_exclusive_error(code: windows::core::HRESULT) -> bool {
        code == AUDCLNT_E_DEVICE_IN_USE
            || code == AUDCLNT_E_EXCLUSIVE_MODE_NOT_ALLOWED
            || code == AUDCLNT_E_DEVICE_INVALIDATED
            || code == AUDCLNT_E_SERVICE_NOT_RUNNING
    }

    /// 打开设备并完成格式协商与独占初始化。
    fn setup_stream(
        device_id_or_label: &str,
        preferred_sample_rate: u32,
        render_event: HANDLE,
    ) -> Result<(IAudioClient, IAudioRenderClient, ExclusiveSampleFormat, u32), String> {
        let enumerator: IMMDeviceEnumerator = unsafe {
            CoCreateInstance(&MMDeviceEnumerator, None::<&IUnknown>, CLSCTX_ALL)
        }
        .map_err(|e| win_err("CoCreateInstance(MMDeviceEnumerator)", &e))?;

        let device = pick_device(&enumerator, device_id_or_label)?;
        let mut last_err = "no supported exclusive-mode stereo format found".to_string();

        for sample_rate in build_candidate_rates(preferred_sample_rate) {
            for format in ExclusiveSampleFormat::ALL {
                let wave_format = build_wave_format(sample_rate, format);
                let format_ptr = core::ptr::addr_of!(wave_format.Format);

                let mut client: IAudioClient = unsafe { device.Activate(CLSCTX_ALL, None) }
                    .map_err(|e| win_err("Activate(IAudioClient)", &e))?;

                let supported = unsafe {
                    client.IsFormatSupported(AUDCLNT_SHAREMODE_EXCLUSIVE, format_ptr, None)
                };
                if !supported.is_ok() {
                    last_err = format!(
                        "format {} @ {} Hz not supported (0x{:08X})",
                        format.label(),
                        sample_rate,
                        supported.0 as u32
                    );
                    continue;
                }

                let mut default_period: i64 = 0;
                let mut min_period: i64 = 0;
                if let Err(e) = unsafe {
                    client.GetDevicePeriod(Some(&mut default_period), Some(&mut min_period))
                } {
                    last_err = format!(
                        "GetDevicePeriod failed for {} @ {} Hz: {}",
                        format.label(),
                        sample_rate,
                        win_err("GetDevicePeriod", &e)
                    );
                    continue;
                }
                let period = default_period
                    .max(min_period)
                    .max(MIN_EXCLUSIVE_PERIOD_HNS);

                let mut init_result = unsafe {
                    client.Initialize(
                        AUDCLNT_SHAREMODE_EXCLUSIVE,
                        AUDCLNT_STREAMFLAGS_EVENTCALLBACK,
                        period,
                        period,
                        format_ptr,
                        None,
                    )
                };

                if let Err(e) = &init_result {
                    if e.code() == AUDCLNT_E_BUFFER_SIZE_NOT_ALIGNED {
                        // MSDN：读取实际缓冲帧数，计算对齐周期，重新激活客户端并以对齐周期初始化。
                        let frames = unsafe { client.GetBufferSize() }
                            .map_err(|e| win_err("GetBufferSize", &e))?;
                        let aligned_hns = calc_aligned_hns(frames, sample_rate);
                        let new_client: IAudioClient = unsafe { device.Activate(CLSCTX_ALL, None) }
                            .map_err(|e| win_err("Activate(IAudioClient) after alignment", &e))?;
                        init_result = unsafe {
                            new_client.Initialize(
                                AUDCLNT_SHAREMODE_EXCLUSIVE,
                                AUDCLNT_STREAMFLAGS_EVENTCALLBACK,
                                aligned_hns,
                                aligned_hns,
                                format_ptr,
                                None,
                            )
                        };
                        client = new_client;
                    }
                }

                match init_result {
                    Ok(()) => {
                        if let Err(e) = unsafe { client.SetEventHandle(render_event) } {
                            last_err = format!(
                                "SetEventHandle failed for {} @ {} Hz: {}",
                                format.label(),
                                sample_rate,
                                win_err("SetEventHandle", &e)
                            );
                            continue;
                        }
                        let render_client: IAudioRenderClient = unsafe { client.GetService() }
                            .map_err(|e| win_err("GetService(IAudioRenderClient)", &e))?;
                        return Ok((client, render_client, format, sample_rate));
                    }
                    Err(e) => {
                        let code = e.code();
                        if is_fatal_exclusive_error(code) {
                            return Err(format!(
                                "WASAPI exclusive mode unavailable ({} @ {} Hz): {}",
                                format.label(),
                                sample_rate,
                                win_err("Initialize", &e)
                            ));
                        }
                        last_err = format!(
                            "Initialize failed for {} @ {} Hz: {}",
                            format.label(),
                            sample_rate,
                            win_err("Initialize", &e)
                        );
                    }
                }
            }
        }

        Err(last_err)
    }

    /// 渲染一个设备缓冲：填充交错立体声 f32 -> 量化写入设备缓冲 -> ReleaseBuffer。
    fn render_one_buffer(
        audio_client: &IAudioClient,
        render_client: &IAudioRenderClient,
        format: ExclusiveSampleFormat,
        scratch: &mut Vec<f32>,
        fill: &mut dyn FnMut(&mut [f32]),
    ) -> Result<(), String> {
        let frames = unsafe { audio_client.GetBufferSize() }
            .map_err(|e| win_err("GetBufferSize", &e))?;
        if frames == 0 {
            return Ok(());
        }
        let sample_count = frames as usize * CHANNELS as usize;
        if scratch.len() < sample_count {
            scratch.resize(sample_count, 0.0);
        }
        let f32_slice = &mut scratch[..sample_count];
        f32_slice.fill(0.0);
        fill(f32_slice);

        let data = unsafe { render_client.GetBuffer(frames) }
            .map_err(|e| win_err("GetBuffer", &e))?;
        if data.is_null() {
            return Err("GetBuffer returned a null buffer pointer".to_string());
        }
        let dst_len = sample_count * format.bytes_per_sample() as usize;
        let dst = unsafe { core::slice::from_raw_parts_mut(data, dst_len) };
        write_converted_samples(f32_slice, dst, format);

        unsafe { render_client.ReleaseBuffer(frames, 0) }
            .map_err(|e| win_err("ReleaseBuffer", &e))
    }

}

#[cfg(windows)]
pub use imp::WasapiExclusiveStream;

// ============================================================================
// 非 Windows 桩实现（保证跨平台编译通过）
// ============================================================================

#[cfg(not(windows))]
pub struct WasapiExclusiveStream {
    _private: (),
}

#[cfg(not(windows))]
impl WasapiExclusiveStream {
    pub fn open<F, E>(
        device_id_or_label: &str,
        preferred_sample_rate: u32,
        fill_stereo_f32: F,
        on_invalidated: E,
    ) -> Result<(Self, u32), String>
    where
        F: FnMut(&mut [f32]) + Send + 'static,
        E: FnMut(String) + Send + 'static,
    {
        let _ = (
            device_id_or_label,
            preferred_sample_rate,
            fill_stereo_f32,
            on_invalidated,
        );
        Err("WASAPI exclusive output is only available on Windows".to_string())
    }

    pub fn play(&self) -> Result<(), String> {
        Err("WASAPI exclusive output is only available on Windows".to_string())
    }

    pub fn pause(&self) -> Result<(), String> {
        Err("WASAPI exclusive output is only available on Windows".to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn candidate_rates_prioritizes_preferred_without_duplicates() {
        assert_eq!(
            build_candidate_rates(48000),
            vec![48000, 44100, 96000, 88200, 192000]
        );
        assert_eq!(
            build_candidate_rates(44100),
            vec![44100, 48000, 96000, 88200, 192000]
        );
        assert_eq!(
            build_candidate_rates(96000),
            vec![96000, 48000, 44100, 88200, 192000]
        );
        assert_eq!(
            build_candidate_rates(88200),
            vec![88200, 48000, 44100, 96000, 192000]
        );
        assert_eq!(
            build_candidate_rates(192000),
            vec![192000, 48000, 44100, 96000, 88200]
        );
        assert_eq!(
            build_candidate_rates(0),
            vec![48000, 44100, 96000, 88200, 192000]
        );
        assert_eq!(
            build_candidate_rates(12345),
            vec![48000, 44100, 96000, 88200, 192000]
        );
        for rates in [
            build_candidate_rates(48000),
            build_candidate_rates(44100),
            build_candidate_rates(96000),
        ] {
            let mut unique = rates.clone();
            unique.sort_unstable();
            unique.dedup();
            assert_eq!(unique.len(), rates.len(), "candidate rates contain duplicates");
        }
    }

    #[test]
    fn aligned_hns_calculation_matches_msd_formula() {
        assert_eq!(calc_aligned_hns(480, 48000), 100_000);
        assert_eq!(calc_aligned_hns(1, 48000), 208);
        assert_eq!(calc_aligned_hns(1000, 48000), 208_333);
        assert_eq!(calc_aligned_hns(448, 44100), 101_587);
        assert_eq!(calc_aligned_hns(0, 48000), 0);
        assert_eq!(calc_aligned_hns(480, 0), 0);
        // 与浮点公式逐项一致
        for &(frames, rate) in &[(240u32, 48000u32), (529, 44100), (1024, 96000), (2048, 192000)] {
            let expected = ((10_000_000.0 * frames as f64 / rate as f64) + 0.5) as i64;
            assert_eq!(calc_aligned_hns(frames, rate), expected);
        }
    }

    #[test]
    fn sample_format_conversion_clamps_and_encodes_correctly() {
        let input: [f32; 5] = [-1.0, 0.0, 1.0, 1.5, -1.5];

        // F32
        let mut out = vec![0u8; input.len() * 4];
        write_converted_samples(&input, &mut out, ExclusiveSampleFormat::F32);
        let expected: Vec<u8> = [-1.0f32, 0.0, 1.0, 1.0, -1.0]
            .iter()
            .flat_map(|v| v.to_le_bytes())
            .collect();
        assert_eq!(out, expected);
        assert_eq!(&out[12..16], &1.0f32.to_le_bytes());

        // I32
        let mut out = vec![0u8; input.len() * 4];
        write_converted_samples(&input, &mut out, ExclusiveSampleFormat::I32);
        let expected: Vec<u8> = [-2_147_483_647i32, 0, 2_147_483_647, 2_147_483_647, -2_147_483_647]
            .iter()
            .flat_map(|v| v.to_le_bytes())
            .collect();
        assert_eq!(out, expected);
        assert_eq!(&out[0..4], &[0x01, 0x00, 0x00, 0x80]);
        assert_eq!(&out[8..12], &[0xFF, 0xFF, 0xFF, 0x7F]);

        // I24In32：24 位有效位左对齐到高 24 位，低 8 位清零
        let mut out = vec![0u8; input.len() * 4];
        write_converted_samples(&input, &mut out, ExclusiveSampleFormat::I24In32);
        let expected: Vec<u8> = [
            (-8_388_607i32) << 8,
            0,
            8_388_607i32 << 8,
            8_388_607i32 << 8,
            (-8_388_607i32) << 8,
        ]
        .iter()
        .flat_map(|v| v.to_le_bytes())
        .collect();
        assert_eq!(out, expected);
        assert_eq!(&out[0..4], &[0x00, 0x01, 0x00, 0x80]);
        assert_eq!(&out[8..12], &[0x00, 0xFF, 0xFF, 0x7F]);
        for chunk in out.chunks_exact(4) {
            assert_eq!(chunk[0], 0, "low 8 bits of I24In32 must be zero");
        }

        // I16
        let mut out = vec![0u8; input.len() * 2];
        write_converted_samples(&input, &mut out, ExclusiveSampleFormat::I16);
        let expected: Vec<u8> = [-32_767i16, 0, 32_767, 32_767, -32_767]
            .iter()
            .flat_map(|v| v.to_le_bytes())
            .collect();
        assert_eq!(out, expected);
        assert_eq!(&out[0..2], &[0x01, 0x80]);
        assert_eq!(&out[4..6], &[0xFF, 0x7F]);

        // NaN 视为 0，不产生未定义字节
        let mut out = vec![0xFFu8; 4];
        write_converted_samples(&[f32::NAN], &mut out, ExclusiveSampleFormat::I16);
        assert_eq!(out, vec![0, 0, 0xFF, 0xFF]);
    }
}
