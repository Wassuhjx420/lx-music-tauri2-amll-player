use std::ffi::c_void;
use std::io::SeekFrom;
use std::mem::ManuallyDrop;
use std::sync::Mutex;

use symphonia::core::io::MediaSource;
use windows::Win32::Foundation::{
    E_FAIL, E_INVALIDARG, E_NOTIMPL, E_POINTER, RPC_E_CHANGED_MODE, S_FALSE, S_OK,
};
use windows::Win32::Media::MediaFoundation::{
    IMFByteStream, IMFSample, IMFSourceReader, MFCreateMFByteStreamOnStream, MFCreateMediaType,
    MFCreateSourceReaderFromByteStream, MFMediaType_Audio, MFAudioFormat_Float, MFShutdown,
    MFStartup, MFSTARTUP_NOSOCKET, MF_BYTESTREAM_CONTENT_TYPE, MF_MT_AUDIO_NUM_CHANNELS,
    MF_MT_AUDIO_SAMPLES_PER_SECOND, MF_MT_MAJOR_TYPE, MF_MT_SUBTYPE, MF_PD_DURATION,
    MF_SOURCE_READERF_CURRENTMEDIATYPECHANGED, MF_SOURCE_READERF_ENDOFSTREAM,
    MF_SOURCE_READERF_ERROR, MF_SOURCE_READER_FIRST_AUDIO_STREAM, MF_SOURCE_READER_MEDIASOURCE,
    MF_VERSION, IMFAttributes,
};
use windows::Win32::System::Com::StructuredStorage::{
    PropVariantClear, PROPVARIANT, PROPVARIANT_0, PROPVARIANT_0_0, PROPVARIANT_0_0_0,
};
use windows::Win32::System::Com::{
    CoInitializeEx, CoUninitialize, ISequentialStream_Impl, IStream, IStream_Impl, COINIT_MULTITHREADED,
    LOCKTYPE, STATFLAG, STATSTG, STGC, STGTY_STREAM, STREAM_SEEK, STREAM_SEEK_CUR,
    STREAM_SEEK_END, STREAM_SEEK_SET,
};
use windows::Win32::System::Variant::{VT_I8, VT_UI8};
use windows_core::{implement, Error, GUID, HRESULT, HSTRING, Interface, Ref, Result as WinResult};

struct StreamState {
    source: Box<dyn MediaSource>,
    pos: u64,
    byte_len: Option<u64>,
}

#[implement(IStream)]
struct MediaSourceIStream {
    state: Mutex<StreamState>,
}

impl MediaSourceIStream {
    fn new(source: Box<dyn MediaSource>) -> Self {
        let byte_len = source.byte_len();
        Self {
            state: Mutex::new(StreamState {
                source,
                pos: 0,
                byte_len,
            }),
        }
    }
}

impl ISequentialStream_Impl for MediaSourceIStream_Impl {
    fn Read(&self, pv: *mut c_void, cb: u32, pcbread: *mut u32) -> HRESULT {
        if cb > 0 && pv.is_null() {
            return E_POINTER;
        }
        if !pcbread.is_null() {
            unsafe { *pcbread = 0 };
        }
        if cb == 0 {
            return S_OK;
        }

        let Ok(mut st) = self.state.lock() else {
            return E_FAIL;
        };
        let buf = unsafe { std::slice::from_raw_parts_mut(pv as *mut u8, cb as usize) };
        let mut total_read = 0usize;
        while total_read < buf.len() {
            match st.source.read(&mut buf[total_read..]) {
                Ok(0) => break,
                Ok(n) => {
                    total_read += n;
                    st.pos = st.pos.saturating_add(n as u64);
                }
                Err(_) => {
                    if total_read == 0 {
                        return E_FAIL;
                    }
                    break;
                }
            }
        }
        if !pcbread.is_null() {
            unsafe { *pcbread = total_read as u32 };
        }
        if total_read == buf.len() {
            S_OK
        } else {
            S_FALSE
        }
    }

    fn Write(&self, _pv: *const c_void, _cb: u32, _pcbwritten: *mut u32) -> HRESULT {
        E_NOTIMPL
    }
}

impl IStream_Impl for MediaSourceIStream_Impl {
    fn Seek(
        &self,
        dlibmove: i64,
        dworigin: STREAM_SEEK,
        plibnewposition: *mut u64,
    ) -> WinResult<()> {
        let mut st = self.state.lock().map_err(|_| Error::from(E_FAIL))?;
        let target = match dworigin {
            STREAM_SEEK_SET => {
                if dlibmove < 0 {
                    return Err(Error::from(E_INVALIDARG));
                }
                dlibmove as u64
            }
            STREAM_SEEK_CUR => st
                .pos
                .checked_add_signed(dlibmove)
                .ok_or_else(|| Error::from(E_INVALIDARG))?,
            STREAM_SEEK_END => {
                let len = st
                    .byte_len
                    .or_else(|| st.source.byte_len())
                    .ok_or_else(|| Error::from(E_FAIL))?;
                len.checked_add_signed(dlibmove)
                    .ok_or_else(|| Error::from(E_INVALIDARG))?
            }
            _ => return Err(Error::from(E_INVALIDARG)),
        };

        let new_pos = st
            .source
            .seek(SeekFrom::Start(target))
            .map_err(|_| Error::from(E_FAIL))?;
        st.pos = new_pos;
        if !plibnewposition.is_null() {
            unsafe { *plibnewposition = new_pos };
        }
        Ok(())
    }

    fn SetSize(&self, _libnewsize: u64) -> WinResult<()> {
        Err(Error::from(E_NOTIMPL))
    }

    fn CopyTo(
        &self,
        _pstm: Ref<IStream>,
        _cb: u64,
        _pcbread: *mut u64,
        _pcbwritten: *mut u64,
    ) -> WinResult<()> {
        Err(Error::from(E_NOTIMPL))
    }

    fn Commit(&self, _grfcommitflags: &STGC) -> WinResult<()> {
        Ok(())
    }

    fn Revert(&self) -> WinResult<()> {
        Ok(())
    }

    fn LockRegion(&self, _liboffset: u64, _cb: u64, _dwlocktype: &LOCKTYPE) -> WinResult<()> {
        Err(Error::from(E_NOTIMPL))
    }

    fn UnlockRegion(&self, _liboffset: u64, _cb: u64, _dwlocktype: u32) -> WinResult<()> {
        Err(Error::from(E_NOTIMPL))
    }

    fn Stat(&self, pstatstg: *mut STATSTG, _grfstatflag: &STATFLAG) -> WinResult<()> {
        if pstatstg.is_null() {
            return Err(Error::from(E_POINTER));
        }
        let st = self.state.lock().map_err(|_| Error::from(E_FAIL))?;
        let Some(len) = st.byte_len.or_else(|| st.source.byte_len()) else {
            return Err(Error::from(E_NOTIMPL));
        };
        unsafe {
            *pstatstg = STATSTG::default();
            (*pstatstg).r#type = STGTY_STREAM.0 as u32;
            (*pstatstg).cbSize = len;
        }
        Ok(())
    }

    fn Clone(&self) -> WinResult<IStream> {
        Err(Error::from(E_NOTIMPL))
    }
}

struct ComUninitGuard {
    should_uninit: bool,
}

impl Drop for ComUninitGuard {
    fn drop(&mut self) {
        if self.should_uninit {
            unsafe { CoUninitialize() };
        }
    }
}

struct MfShutdownGuard;

impl Drop for MfShutdownGuard {
    fn drop(&mut self) {
        unsafe {
            let _ = MFShutdown();
        }
    }
}

pub enum MfPacketResult {
    Samples {
        sample_rate: u32,
        channels: usize,
    },
    Eof,
}

pub struct MfAudioDecoder {
    reader: IMFSourceReader,
    sample_rate: u32,
    channels: usize,
    duration_ms: Option<u64>,
    _mf_guard: MfShutdownGuard,
    _com_guard: ComUninitGuard,
}

fn ext_to_mf_mime(ext: Option<&str>) -> Option<&'static str> {
    match ext?.to_ascii_lowercase().as_str() {
        "mp3" => Some("audio/mpeg"),
        "aac" => Some("audio/aac"),
        "m4a" | "mp4" => Some("audio/mp4"),
        "flac" => Some("audio/flac"),
        "wav" => Some("audio/wav"),
        "wma" => Some("audio/x-ms-wma"),
        "ogg" | "opus" => Some("audio/ogg"),
        "webm" => Some("audio/webm"),
        "mkv" | "mka" => Some("audio/x-matroska"),
        "aiff" | "aif" => Some("audio/aiff"),
        _ => None,
    }
}

impl MfAudioDecoder {
    pub fn open(source: Box<dyn MediaSource>, ext_hint: Option<&str>) -> Result<Self, String> {
        let com_hr = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        let should_uninit = if com_hr == S_OK || com_hr == S_FALSE {
            true
        } else if com_hr == RPC_E_CHANGED_MODE {
            false
        } else {
            return Err(format!("CoInitializeEx failed: {com_hr:?}"));
        };
        let com_guard = ComUninitGuard { should_uninit };

        unsafe {
            MFStartup(MF_VERSION, MFSTARTUP_NOSOCKET)
                .map_err(|e| format!("MFStartup failed: {e}"))?;
        }
        let mf_guard = MfShutdownGuard;

        let com_stream: IStream = MediaSourceIStream::new(source).into();
        let byte_stream: IMFByteStream = unsafe { MFCreateMFByteStreamOnStream(&com_stream) }
            .map_err(|e| format!("MFCreateMFByteStreamOnStream failed: {e}"))?;

        if let Some(mime) = ext_to_mf_mime(ext_hint) {
            if let Ok(attrs) = byte_stream.cast::<IMFAttributes>() {
                let h = HSTRING::from(mime);
                let _ = unsafe { attrs.SetString(&MF_BYTESTREAM_CONTENT_TYPE, &h) };
            }
        }

        let reader: IMFSourceReader =
            unsafe { MFCreateSourceReaderFromByteStream(&byte_stream, None) }
                .map_err(|e| format!("MFCreateSourceReaderFromByteStream failed: {e}"))?;

        let stream_idx = MF_SOURCE_READER_FIRST_AUDIO_STREAM.0 as u32;
        unsafe {
            reader
                .SetStreamSelection(stream_idx, true)
                .map_err(|e| format!("MF SetStreamSelection failed: {e}"))?;

            let out_type = MFCreateMediaType().map_err(|e| format!("MFCreateMediaType failed: {e}"))?;
            out_type
                .SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio)
                .map_err(|e| format!("MF SetGUID major failed: {e}"))?;
            out_type
                .SetGUID(&MF_MT_SUBTYPE, &MFAudioFormat_Float)
                .map_err(|e| format!("MF SetGUID float failed: {e}"))?;
            reader
                .SetCurrentMediaType(stream_idx, None, &out_type)
                .map_err(|e| format!("MF SetCurrentMediaType(Float) failed: {e}"))?;
        }

        let (sample_rate, channels) = read_media_format(&reader, stream_idx)?;
        let duration_ms = read_duration_ms(&reader);

        Ok(Self {
            reader,
            sample_rate,
            channels,
            duration_ms,
            _mf_guard: mf_guard,
            _com_guard: com_guard,
        })
    }

    pub fn sample_rate(&self) -> u32 {
        self.sample_rate
    }

    #[cfg(test)]
    pub fn channels(&self) -> usize {
        self.channels
    }

    pub fn duration_ms(&self) -> Option<u64> {
        self.duration_ms
    }

    pub fn seek(&mut self, time_sec: f64) -> Result<(), String> {
        let pos_100ns = (time_sec.max(0.0) * 10_000_000.0).round() as i64;
        let mut prop = PROPVARIANT {
            Anonymous: PROPVARIANT_0 {
                Anonymous: ManuallyDrop::new(PROPVARIANT_0_0 {
                    vt: VT_I8,
                    wReserved1: 0,
                    wReserved2: 0,
                    wReserved3: 0,
                    Anonymous: PROPVARIANT_0_0_0 { hVal: pos_100ns },
                }),
            },
        };
        let guid_null = GUID::zeroed();
        let res = unsafe { self.reader.SetCurrentPosition(&guid_null, &prop) };
        unsafe {
            let _ = PropVariantClear(&mut prop);
        }
        res.map_err(|e| format!("MF SetCurrentPosition failed: {e}"))?;
        let _ = unsafe { self.reader.Flush(MF_SOURCE_READER_FIRST_AUDIO_STREAM.0 as u32) };
        Ok(())
    }

    pub fn read_packet(&mut self, out_pcm: &mut Vec<f32>) -> Result<MfPacketResult, String> {
        out_pcm.clear();
        let stream_idx = MF_SOURCE_READER_FIRST_AUDIO_STREAM.0 as u32;
        loop {
            let mut flags = 0u32;
            let mut timestamp = 0i64;
            let mut sample: Option<IMFSample> = None;

            unsafe {
                self.reader
                    .ReadSample(
                        stream_idx,
                        0,
                        None,
                        Some(&mut flags),
                        Some(&mut timestamp),
                        Some(&mut sample),
                    )
                    .map_err(|e| format!("MF ReadSample failed: {e}"))?;
            }

            if (flags & MF_SOURCE_READERF_ERROR.0 as u32) != 0 {
                return Err("MF source reader reported stream error".to_string());
            }
            if (flags & MF_SOURCE_READERF_CURRENTMEDIATYPECHANGED.0 as u32) != 0 {
                if let Ok((sr, ch)) = read_media_format(&self.reader, stream_idx) {
                    self.sample_rate = sr;
                    self.channels = ch;
                }
            }
            if let Some(s) = sample {
                let buf = unsafe {
                    s.ConvertToContiguousBuffer()
                        .map_err(|e| format!("MF ConvertToContiguousBuffer failed: {e}"))?
                };
                struct UnlockGuard<'a>(&'a windows::Win32::Media::MediaFoundation::IMFMediaBuffer);
                impl Drop for UnlockGuard<'_> {
                    fn drop(&mut self) {
                        let _ = unsafe { self.0.Unlock() };
                    }
                }
                let mut ptr = std::ptr::null_mut();
                let mut cur_len = 0u32;
                unsafe {
                    buf.Lock(&mut ptr, None, Some(&mut cur_len))
                        .map_err(|e| format!("MF buffer Lock failed: {e}"))?;
                }
                let _unlock = UnlockGuard(&buf);
                if !ptr.is_null() && cur_len >= 4 {
                    let byte_slice = unsafe { std::slice::from_raw_parts(ptr, cur_len as usize) };
                    out_pcm.reserve(byte_slice.len() / 4);
                    for chunk in byte_slice.chunks_exact(4) {
                        let sample = f32::from_le_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]);
                        out_pcm.push(if sample.is_finite() { sample } else { 0.0 });
                    }
                }
                if !out_pcm.is_empty() {
                    return Ok(MfPacketResult::Samples {
                        sample_rate: self.sample_rate,
                        channels: self.channels,
                    });
                }
            }
            if (flags & MF_SOURCE_READERF_ENDOFSTREAM.0 as u32) != 0 {
                return Ok(MfPacketResult::Eof);
            }
        }
    }
}

fn read_media_format(reader: &IMFSourceReader, stream_idx: u32) -> Result<(u32, usize), String> {
    let media_type = unsafe {
        reader
            .GetCurrentMediaType(stream_idx)
            .map_err(|e| format!("MF GetCurrentMediaType failed: {e}"))?
    };
    let sr = unsafe {
        media_type
            .GetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND)
            .map_err(|e| format!("MF sample rate missing: {e}"))?
    }
    .max(8000);
    let ch = unsafe {
        media_type
            .GetUINT32(&MF_MT_AUDIO_NUM_CHANNELS)
            .map_err(|e| format!("MF channel count missing: {e}"))?
    }
    .max(1) as usize;
    Ok((sr, ch))
}

fn read_duration_ms(reader: &IMFSourceReader) -> Option<u64> {
    let mut prop = unsafe {
        reader
            .GetPresentationAttribute(MF_SOURCE_READER_MEDIASOURCE.0 as u32, &MF_PD_DURATION)
            .ok()?
    };
    let ms = unsafe {
        let inner = &prop.Anonymous.Anonymous;
        if inner.vt == VT_UI8 {
            Some(inner.Anonymous.uhVal / 10_000)
        } else if inner.vt == VT_I8 && inner.Anonymous.hVal >= 0 {
            Some((inner.Anonymous.hVal as u64) / 10_000)
        } else {
            None
        }
    };
    unsafe {
        let _ = PropVariantClear(&mut prop);
    }
    ms
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Cursor, Read, Seek};

    struct MemMediaSource(Cursor<Vec<u8>>);

    impl Read for MemMediaSource {
        fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
            self.0.read(buf)
        }
    }
    impl Seek for MemMediaSource {
        fn seek(&mut self, pos: SeekFrom) -> std::io::Result<u64> {
            self.0.seek(pos)
        }
    }
    impl MediaSource for MemMediaSource {
        fn is_seekable(&self) -> bool {
            true
        }
        fn byte_len(&self) -> Option<u64> {
            Some(self.0.get_ref().len() as u64)
        }
    }

    fn build_test_wav(sample_rate: u32, channels: u16, frames: usize) -> Vec<u8> {
        let data_bytes = frames * (channels as usize) * 2;
        let mut wav = Vec::with_capacity(44 + data_bytes);
        wav.extend_from_slice(b"RIFF");
        wav.extend_from_slice(&((36 + data_bytes) as u32).to_le_bytes());
        wav.extend_from_slice(b"WAVEfmt ");
        wav.extend_from_slice(&16u32.to_le_bytes());
        wav.extend_from_slice(&1u16.to_le_bytes()); // PCM
        wav.extend_from_slice(&channels.to_le_bytes());
        wav.extend_from_slice(&sample_rate.to_le_bytes());
        let byte_rate = sample_rate * (channels as u32) * 2;
        wav.extend_from_slice(&byte_rate.to_le_bytes());
        wav.extend_from_slice(&(channels * 2).to_le_bytes());
        wav.extend_from_slice(&16u16.to_le_bytes());
        wav.extend_from_slice(b"data");
        wav.extend_from_slice(&(data_bytes as u32).to_le_bytes());
        for i in 0..frames {
            let s = (((i as f32 * 440.0 * 2.0 * std::f32::consts::PI) / sample_rate as f32).sin()
                * 16000.0) as i16;
            for _ in 0..channels {
                wav.extend_from_slice(&s.to_le_bytes());
            }
        }
        wav
    }

    #[test]
    fn mf_decoder_decodes_in_memory_wav_to_float() {
        let wav = build_test_wav(44100, 2, 4410);
        let src = Box::new(MemMediaSource(Cursor::new(wav)));
        let mut dec = MfAudioDecoder::open(src, Some("wav")).expect("MF open wav");
        assert_eq!(dec.sample_rate(), 44100);
        assert_eq!(dec.channels(), 2);
        let mut pcm = Vec::new();
        let mut total_samples = 0usize;
        loop {
            match dec.read_packet(&mut pcm).expect("MF read packet") {
                MfPacketResult::Samples { .. } => {
                    total_samples += pcm.len();
                    assert!(pcm.iter().all(|v| v.is_finite() && v.abs() <= 1.05));
                }
                MfPacketResult::Eof => break,
            }
        }
        assert_eq!(total_samples, 4410 * 2);
    }
}
