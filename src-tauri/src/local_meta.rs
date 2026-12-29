use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

use base64::engine::general_purpose::STANDARD as BASE64;
use base64::Engine;
use serde::{Deserialize, Serialize};

use lofty::config::WriteOptions;
use lofty::file::{AudioFile, TaggedFileExt};
use lofty::picture::{MimeType, Picture, PictureType};
use lofty::probe::Probe;
use lofty::tag::{Accessor, ItemKey, ItemValue, Tag, TagItem};

/// Single embedded cover size limit (12 MB) to avoid huge allocations.
const MAX_PICTURE_BYTES: usize = 12 * 1024 * 1024;

const SUPPORTED_EXTS: &[&str] = &[
    "mp3", "flac", "m4a", "aac", "ogg", "opus", "wav", "wma", "ape", "aiff", "aif",
];

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReplayGainInfo {
    pub track_gain_db: Option<f32>,
    pub track_peak: Option<f32>,
    pub album_gain_db: Option<f32>,
    pub album_peak: Option<f32>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LocalAudioMeta {
    pub path: String,
    pub name: String,
    pub singer: String,
    pub album_name: String,
    pub duration_ms: u64,
    pub interval: String, // "mm:ss" 或空串
    pub ext: String,      // 不含前导点，小写，如 "flac" / "mp3"
    pub file_size: u64,
    #[serde(default)]
    pub mtime_ms: i64,
    #[serde(default)]
    pub replay_gain: Option<ReplayGainInfo>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WriteAudioTagsInput {
    pub file_path: String,
    pub title: Option<String>,
    pub artist: Option<String>,
    pub album: Option<String>,
    pub lyric: Option<String>,
    pub cover_bytes: Option<Vec<u8>>,
    pub cover_mime: Option<String>,
}

pub fn is_supported_audio_ext(ext: &str) -> bool {
    let normalized = ext.trim().trim_start_matches('.').to_ascii_lowercase();
    SUPPORTED_EXTS.contains(&normalized.as_str())
}

fn normalize_ext(path: &Path) -> String {
    path.extension()
        .and_then(|s| s.to_str())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default()
}

fn format_interval(ms: u64) -> String {
    if ms == 0 {
        return String::new();
    }
    let total_secs = ms / 1000;
    let mins = total_secs / 60;
    let secs = total_secs % 60;
    format!("{mins:02}:{secs:02}")
}

fn file_stem_name(path: &Path) -> String {
    path.file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_string()
}

fn pick_tag(tagged_file: &lofty::file::TaggedFile) -> Option<&Tag> {
    tagged_file.primary_tag().or_else(|| tagged_file.first_tag())
}

fn parse_replay_gain_db(value: &str) -> Option<f32> {
    let value = value.trim().to_ascii_lowercase();
    let number = value.strip_suffix("db").unwrap_or(&value).trim();
    number.parse::<f32>().ok().filter(|v| v.is_finite())
}

fn parse_replay_gain_peak(value: &str) -> Option<f32> {
    value
        .trim()
        .parse::<f32>()
        .ok()
        .filter(|v| v.is_finite() && *v > 0.0)
}

fn parse_r128_gain_db(value: &str) -> Option<f32> {
    // Opus/Vorbis R128 gains are signed Q7.8, referenced to -23 LUFS.
    // ReplayGain uses -18 LUFS, hence the +5 dB reference adjustment.
    value.trim().parse::<i16>().ok().map(|v| v as f32 / 256.0 + 5.0)
}

fn replay_gain_item_key(item: &TagItem) -> Option<String> {
    let raw = match item.key() {
        ItemKey::ReplayGainTrackGain => "REPLAYGAIN_TRACK_GAIN",
        ItemKey::ReplayGainTrackPeak => "REPLAYGAIN_TRACK_PEAK",
        ItemKey::ReplayGainAlbumGain => "REPLAYGAIN_ALBUM_GAIN",
        ItemKey::ReplayGainAlbumPeak => "REPLAYGAIN_ALBUM_PEAK",
        // Lofty normally maps TXXX descriptions to ItemKey, but also handle
        // generic user-text items and explicitly prefixed freeform keys.
        ItemKey::Unknown(key) if key.eq_ignore_ascii_case("TXXX") => item.description(),
        ItemKey::Unknown(key) => key,
        _ => return None,
    };
    let upper = raw.trim().to_ascii_uppercase();
    let key = upper
        .strip_prefix("----:COM.APPLE.ITUNES:")
        .or_else(|| upper.strip_prefix("TXXX:"))
        .unwrap_or(&upper);
    Some(key.trim().to_string())
}

fn extract_replay_gain_from_file(tagged_file: &lofty::file::TaggedFile) -> Option<ReplayGainInfo> {
    let mut info = ReplayGainInfo::default();
    let mut r128_track = None;
    let mut r128_album = None;
    for tag in tagged_file.tags() {
        for item in tag.items() {
            let Some(key) = replay_gain_item_key(item) else {
                continue;
            };
            let Some(text) = item.value().text() else {
                continue;
            };
            for value in text.split('\0') {
                match key.as_str() {
                    "REPLAYGAIN_TRACK_GAIN" => {
                        info.track_gain_db = info.track_gain_db.or_else(|| parse_replay_gain_db(value));
                    }
                    "REPLAYGAIN_TRACK_PEAK" => {
                        info.track_peak = info.track_peak.or_else(|| parse_replay_gain_peak(value));
                    }
                    "REPLAYGAIN_ALBUM_GAIN" => {
                        info.album_gain_db = info.album_gain_db.or_else(|| parse_replay_gain_db(value));
                    }
                    "REPLAYGAIN_ALBUM_PEAK" => {
                        info.album_peak = info.album_peak.or_else(|| parse_replay_gain_peak(value));
                    }
                    "R128_TRACK_GAIN" => r128_track = r128_track.or_else(|| parse_r128_gain_db(value)),
                    "R128_ALBUM_GAIN" => r128_album = r128_album.or_else(|| parse_r128_gain_db(value)),
                    _ => {}
                }
            }
        }
    }
    // Prefer explicit ReplayGain over R128 irrespective of tag/item ordering.
    info.track_gain_db = info.track_gain_db.or(r128_track);
    info.album_gain_db = info.album_gain_db.or(r128_album);
    (info != ReplayGainInfo::default()).then_some(info)
}

pub fn read_replay_gain(path: &Path) -> Option<ReplayGainInfo> {
    let tagged_file = lofty::read_from_path(path).ok()?;
    extract_replay_gain_from_file(&tagged_file)
}

pub fn read_local_meta(path: &Path) -> Result<LocalAudioMeta, String> {
    if !path.is_file() {
        return Err(format!("文件不存在: {}", path.display()));
    }
    let metadata = fs::metadata(path).ok();
    let file_size = metadata.as_ref().map(|m| m.len()).unwrap_or(0);
    let mtime_ms = metadata
        .and_then(|m| m.modified().ok())
        .map(|time| match time.duration_since(std::time::UNIX_EPOCH) {
            Ok(d) => i64::try_from(d.as_millis()).unwrap_or(i64::MAX),
            Err(e) => -i64::try_from(e.duration().as_millis()).unwrap_or(i64::MAX),
        })
        .unwrap_or(0);
    let ext = normalize_ext(path);
    let mut name = file_stem_name(path);
    let mut singer = String::new();
    let mut album_name = String::new();
    let mut duration_ms = 0u64;
    let mut replay_gain = None;

    if let Ok(tagged_file) = lofty::read_from_path(path) {
        replay_gain = extract_replay_gain_from_file(&tagged_file);
        if let Some(tag) = pick_tag(&tagged_file) {
            if let Some(title) = tag.title() {
                let title = title.trim();
                if !title.is_empty() {
                    name = title.to_string();
                }
            }
            if let Some(artist) = tag.artist() {
                singer = artist.trim().to_string();
            }
            if let Some(album) = tag.album() {
                album_name = album.trim().to_string();
            }
        }
        duration_ms = tagged_file.properties().duration().as_millis() as u64;
    }

    let interval = format_interval(duration_ms);
    let path_str = path.to_string_lossy().to_string();

    Ok(LocalAudioMeta {
        path: path_str,
        name,
        singer,
        album_name,
        duration_ms,
        interval,
        ext,
        file_size,
        mtime_ms,
        replay_gain,
    })
}

pub fn scan_local_dir(
    dir: &Path,
    recursive: bool,
    max_files: usize,
) -> Result<Vec<LocalAudioMeta>, String> {
    if !dir.exists() {
        return Err(format!("目录不存在: {}", dir.display()));
    }
    if !dir.is_dir() {
        return Err(format!("路径不是目录: {}", dir.display()));
    }
    let limit = max_files.max(1).min(20_000);

    let mut results: Vec<LocalAudioMeta> = Vec::new();
    let mut visited: HashSet<PathBuf> = HashSet::new();
    let mut stack: Vec<PathBuf> = Vec::new();
    if let Ok(canon) = fs::canonicalize(dir) {
        visited.insert(canon);
    }
    stack.push(dir.to_path_buf());

    while let Some(current) = stack.pop() {
        if results.len() >= limit {
            break;
        }
        let entries = match fs::read_dir(&current) {
            Ok(entries) => entries,
            Err(_) => continue,
        };
        // Collect for deterministic ordering within a directory.
        let mut sub_dirs: Vec<PathBuf> = Vec::new();
        let mut files: Vec<PathBuf> = Vec::new();
        for entry in entries.flatten() {
            let path = entry.path();
            let file_type = match entry.file_type() {
                Ok(ft) => ft,
                Err(_) => continue,
            };
            let file_name = entry.file_name();
            let file_name_str = file_name.to_string_lossy();
            if file_type.is_dir() {
                if !recursive {
                    continue;
                }
                // Skip hidden directories.
                if file_name_str.starts_with('.') {
                    continue;
                }
                let canon = match fs::canonicalize(&path) {
                    Ok(c) => c,
                    Err(_) => continue,
                };
                if !visited.insert(canon) {
                    continue;
                }
                sub_dirs.push(path);
            } else if file_type.is_file() {
                let ext = normalize_ext(&path);
                if is_supported_audio_ext(&ext) {
                    files.push(path);
                }
            } else if file_type.is_symlink() {
                // Follow file symlinks only; never traverse symlinked dirs (loop safety).
                if let Ok(meta) = fs::metadata(&path) {
                    if meta.is_file() {
                        let ext = normalize_ext(&path);
                        if is_supported_audio_ext(&ext) {
                            files.push(path);
                        }
                    }
                }
            }
        }

        // Sort files by name, then push subdirectories in reverse so DFS pops in sorted order.
        files.sort_by(|a, b| a.file_name().cmp(&b.file_name()));
        for file in files {
            if results.len() >= limit {
                break;
            }
            if let Ok(meta) = read_local_meta(&file) {
                results.push(meta);
            }
        }
        sub_dirs.sort_by(|a, b| a.file_name().cmp(&b.file_name()));
        // Push in reverse so that the lexicographically smallest is visited first.
        for sub in sub_dirs.into_iter().rev() {
            stack.push(sub);
        }
    }

    results.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(results)
}

pub fn read_embedded_pic_data_url(path: &Path) -> Result<Option<String>, String> {
    if !path.is_file() {
        return Err(format!("文件不存在: {}", path.display()));
    }
    let tagged_file =
        lofty::read_from_path(path).map_err(|e| format!("解析音频标签失败: {e}"))?;
    let Some(tag) = pick_tag(&tagged_file) else {
        return Ok(None);
    };
    let pictures = tag.pictures();
    let chosen = pictures
        .iter()
        .find(|p| p.pic_type() == PictureType::CoverFront && !p.data().is_empty())
        .or_else(|| pictures.iter().find(|p| !p.data().is_empty()));
    let Some(pic) = chosen else {
        return Ok(None);
    };
    let data = pic.data();
    if data.is_empty() || data.len() > MAX_PICTURE_BYTES {
        return Ok(None);
    }
    let mime = pic
        .mime_type()
        .map(|m| m.to_string())
        .filter(|m| !m.trim().is_empty())
        .unwrap_or_else(|| "image/jpeg".to_string());
    let b64 = BASE64.encode(data);
    Ok(Some(format!("data:{mime};base64,{b64}")))
}

pub fn read_embedded_lyric(path: &Path) -> Result<Option<String>, String> {
    if !path.is_file() {
        return Err(format!("文件不存在: {}", path.display()));
    }
    let tagged_file =
        lofty::read_from_path(path).map_err(|e| format!("解析音频标签失败: {e}"))?;
    let Some(tag) = pick_tag(&tagged_file) else {
        return Ok(None);
    };
    if let Some(text) = tag.get_string(&ItemKey::Lyrics) {
        if !text.trim().is_empty() {
            return Ok(Some(text.to_string()));
        }
    }
    for item in tag.items() {
        let key_matches = match item.key() {
            ItemKey::Lyrics => true,
            ItemKey::Unknown(unknown) => {
                let upper = unknown.to_ascii_uppercase();
                matches!(upper.as_str(), "LYRICS" | "UNSYNCEDLYRICS" | "USLT")
            }
            _ => false,
        };
        if !key_matches {
            continue;
        }
        if let ItemValue::Text(text) = item.value() {
            if !text.trim().is_empty() {
                return Ok(Some(text.clone()));
            }
        }
    }
    Ok(None)
}

fn mime_type_from_str(mime: Option<&str>, bytes: &[u8]) -> Option<MimeType> {
    // Image bytes are authoritative: cover servers may mislabel PNG/WebP as JPEG.
    if bytes.starts_with(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]) {
        return Some(MimeType::Png);
    }
    if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        return Some(MimeType::Jpeg);
    }
    if bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(&b"WEBP"[..]) {
        // lofty 0.22 has no dedicated WebP variant.
        return Some(MimeType::Unknown("image/webp".to_string()));
    }
    if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
        return Some(MimeType::Gif);
    }

    let normalized = mime
        .map(|m| m.trim().to_ascii_lowercase())
        .filter(|m| !m.is_empty());
    if let Some(m) = normalized {
        if m.contains("png") {
            return Some(MimeType::Png);
        }
        if m.contains("webp") {
            return Some(MimeType::Unknown("image/webp".to_string()));
        }
        if m.contains("gif") {
            return Some(MimeType::Gif);
        }
        if m.contains("bmp") {
            return Some(MimeType::Bmp);
        }
        if m.contains("tiff") {
            return Some(MimeType::Tiff);
        }
        if m.contains("jpeg") || m.contains("jpg") {
            return Some(MimeType::Jpeg);
        }
    }
    None
}

pub fn write_audio_tags(input: &WriteAudioTagsInput) -> Result<(), String> {
    let path = PathBuf::from(&input.file_path);
    if !path.is_file() {
        return Err(format!("文件不存在: {}", path.display()));
    }
    let ext = normalize_ext(&path);
    // APE tags cannot hold the metadata we write reliably; silently skip.
    if ext == "ape" {
        return Ok(());
    }
    if !is_supported_audio_ext(&ext) {
        return Ok(());
    }

    let mut tagged_file = Probe::open(&path)
        .map_err(|e| format!("打开音频文件失败: {e}"))?
        .read()
        .map_err(|e| format!("解析音频标签失败: {e}"))?;

    let tag_type = tagged_file.primary_tag_type();
    if tagged_file.primary_tag().is_none() {
        let tag = Tag::new(tag_type);
        tagged_file.insert_tag(tag);
    }
    let tag = tagged_file
        .primary_tag_mut()
        .ok_or_else(|| "无法获取音频标签".to_string())?;

    if let Some(title) = &input.title {
        tag.set_title(title.clone());
    }
    if let Some(artist) = &input.artist {
        tag.set_artist(artist.clone());
    }
    if let Some(album) = &input.album {
        tag.set_album(album.clone());
    }
    if let Some(lyric) = &input.lyric {
        if !lyric.trim().is_empty() {
            tag.remove_key(&ItemKey::Lyrics);
            tag.push(TagItem::new(
                ItemKey::Lyrics,
                ItemValue::Text(lyric.clone()),
            ));
        }
    }
    if let Some(bytes) = &input.cover_bytes {
        if !bytes.is_empty() && bytes.len() <= MAX_PICTURE_BYTES {
            let mime = mime_type_from_str(input.cover_mime.as_deref(), bytes);
            tag.remove_picture_type(PictureType::CoverFront);
            let picture = Picture::new_unchecked(
                PictureType::CoverFront,
                mime,
                None,
                bytes.clone(),
            );
            tag.push_picture(picture);
        }
    }

    tagged_file
        .save_to_path(&path, WriteOptions::default())
        .map_err(|e| format!("保存音频标签失败: {e}"))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn build_minimal_wav(path: &Path, pcm_frames: usize) {
        let sample_rate: u32 = 8000;
        let channels: u16 = 1;
        let bits_per_sample: u16 = 16;
        let data_len = (pcm_frames * channels as usize * (bits_per_sample as usize / 8)) as u32;
        let riff_len = 36 + data_len;
        let byte_rate = sample_rate * channels as u32 * (bits_per_sample as u32 / 8);
        let block_align = channels * (bits_per_sample / 8);

        let mut buf: Vec<u8> = Vec::with_capacity(44 + data_len as usize);
        buf.extend_from_slice(b"RIFF");
        buf.extend_from_slice(&riff_len.to_le_bytes());
        buf.extend_from_slice(b"WAVE");
        buf.extend_from_slice(b"fmt ");
        buf.extend_from_slice(&16u32.to_le_bytes());
        buf.extend_from_slice(&1u16.to_le_bytes()); // PCM
        buf.extend_from_slice(&channels.to_le_bytes());
        buf.extend_from_slice(&sample_rate.to_le_bytes());
        buf.extend_from_slice(&byte_rate.to_le_bytes());
        buf.extend_from_slice(&block_align.to_le_bytes());
        buf.extend_from_slice(&bits_per_sample.to_le_bytes());
        buf.extend_from_slice(b"data");
        buf.extend_from_slice(&data_len.to_le_bytes());
        buf.resize(44 + data_len as usize, 0);
        fs::write(path, &buf).unwrap();
    }

    fn minimal_png() -> Vec<u8> {
        // 1x1 transparent PNG
        const PNG_1X1: &[u8] = &[
            0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49,
            0x48, 0x44, 0x52, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06,
            0x00, 0x00, 0x00, 0x1F, 0x15, 0xC4, 0x89, 0x00, 0x00, 0x00, 0x0A, 0x49, 0x44,
            0x41, 0x54, 0x78, 0x9C, 0x63, 0x00, 0x01, 0x00, 0x00, 0x05, 0x00, 0x01, 0x0D,
            0x0A, 0x2D, 0xB4, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45, 0x4E, 0x44, 0xAE, 0x42,
            0x60, 0x82,
        ];
        PNG_1X1.to_vec()
    }

    fn unique_temp_file(name: &str) -> PathBuf {
        let mut p = std::env::temp_dir();
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        p.push(format!("lx_local_meta_{pid}_{nanos}_{name}", pid = std::process::id()));
        p
    }

    #[test]
    fn replay_gain_db_accepts_optional_units_and_rejects_non_finite_or_junk() {
        for (text, expected) in [
            ("-6.42 dB", -6.42), ("+1.25dB", 1.25), (" 0 DB ", 0.0),
            (" -3.5 ", -3.5), ("1e1 db", 10.0),
        ] {
            assert_eq!(parse_replay_gain_db(text), Some(expected));
        }
        for text in ["", "dB", "NaN dB", "inf", "-Infinity dB", "1e99", "-6 db junk", "1,5"] {
            assert_eq!(parse_replay_gain_db(text), None, "{text}");
        }
    }

    #[test]
    fn replay_gain_peak_requires_a_finite_positive_linear_value() {
        for (text, expected) in [(" 0.9876 ", 0.9876), ("1.25", 1.25), ("1e-3", 0.001)] {
            assert_eq!(parse_replay_gain_peak(text), Some(expected));
        }
        for text in ["", "0", "-0", "-1", "NaN", "inf", "1e99", "0.9 dB", "0.5x"] {
            assert_eq!(parse_replay_gain_peak(text), None, "{text}");
        }
    }

    #[test]
    fn r128_gain_converts_signed_q7_8_and_reference_level() {
        for (text, expected) in [("0", 5.0), (" -2560 ", -5.0), ("+1280", 10.0), ("-32768", -123.0), ("32767", 132.9961)] {
            assert_eq!(parse_r128_gain_db(text), Some(expected));
        }
        for text in ["", "NaN", "256.0", "256 dB", "32768", "-32769", "999999999999"] {
            assert_eq!(parse_r128_gain_db(text), None, "{text}");
        }
    }

    #[test]
    fn replay_gain_scans_all_tags_freeform_keys_descriptions_and_r128_fallback() {
        use lofty::file::{FileType, TaggedFile};
        use lofty::properties::FileProperties;
        use lofty::tag::TagType;
        let mut first = Tag::new(TagType::Id3v2);
        for (key, value) in [("r128_track_gain", "-2560"), ("R128_ALBUM_GAIN", "-1280"), ("replaygain_track_gain", "NaN dB")] {
            first.push_unchecked(TagItem::new(ItemKey::Unknown(key.into()), ItemValue::Text(value.into())));
        }
        let mut second = Tag::new(TagType::Ape);
        for (key, value) in [("----:com.apple.iTunes:RePlAyGaIn_TrAcK_GaIn", "-6.42 dB"), ("TXXX:replaygain_track_peak", "0\0NaN\00.99")] {
            second.push_unchecked(TagItem::new(ItemKey::Unknown(key.into()), ItemValue::Text(value.into())));
        }
        let mut described = TagItem::new(ItemKey::Unknown("TXXX".into()), ItemValue::Text("1.1".into()));
        described.set_description("replaygain_album_peak".into());
        second.push_unchecked(described);
        let file = TaggedFile::new(FileType::Wav, FileProperties::default(), vec![first, second]);
        assert_eq!(extract_replay_gain_from_file(&file), Some(ReplayGainInfo {
            track_gain_db: Some(-6.42), track_peak: Some(0.99), album_gain_db: Some(0.0), album_peak: Some(1.1),
        }));
    }

    #[test]
    fn replay_gain_tagged_wav_roundtrip_and_metadata_defaults() {
        use lofty::id3::v2::Id3v2Tag;
        use lofty::tag::TagExt;
        let path = unique_temp_file("replay_gain.wav");
        build_minimal_wav(&path, 8000);
        assert_eq!(read_replay_gain(&path), None);
        let mut tag = Id3v2Tag::new();
        for (key, value) in [
            ("replaygain_track_gain", "-6.42 dB"), ("REPLAYGAIN_TRACK_PEAK", "0.98"),
            ("r128_album_gain", "-2560"), ("REPLAYGAIN_ALBUM_PEAK", "1.1"),
        ] {
            tag.insert_user_text(key.into(), value.into());
        }
        tag.save_to_path(&path, WriteOptions::default()).unwrap();
        let expected = ReplayGainInfo { track_gain_db: Some(-6.42), track_peak: Some(0.98), album_gain_db: Some(-5.0), album_peak: Some(1.1) };
        assert_eq!(read_replay_gain(&path), Some(expected.clone()));
        let meta = read_local_meta(&path).unwrap();
        assert_eq!(meta.replay_gain, Some(expected));
        let modified_ms = fs::metadata(&path).unwrap().modified().unwrap().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() as i64;
        assert_eq!(meta.mtime_ms, modified_ms);
        assert!(meta.mtime_ms > 0);
        let mut json = serde_json::to_value(&meta).unwrap();
        assert!(json["replayGain"]["trackGainDb"].is_number());
        json.as_object_mut().unwrap().remove("mtimeMs");
        json.as_object_mut().unwrap().remove("replayGain");
        let legacy: LocalAudioMeta = serde_json::from_value(json).unwrap();
        assert_eq!(legacy.mtime_ms, 0);
        assert_eq!(legacy.replay_gain, None);
        fs::remove_file(&path).unwrap();
        assert_eq!(read_replay_gain(&path), None);
        fs::write(&path, b"not audio").unwrap();
        assert_eq!(read_replay_gain(&path), None);
        fs::remove_file(&path).unwrap();
    }

    #[test]
    fn supported_ext_and_interval_formatting() {
        assert!(is_supported_audio_ext("mp3"));
        assert!(is_supported_audio_ext("FLAC"));
        assert!(is_supported_audio_ext(".M4a"));
        assert!(is_supported_audio_ext("aiff"));
        assert!(!is_supported_audio_ext("txt"));
        assert!(!is_supported_audio_ext(""));
        assert_eq!(format_interval(0), "");
        assert_eq!(format_interval(1000), "00:01");
        assert_eq!(format_interval(225_000), "03:45");
        assert_eq!(format_interval(3_723_000), "62:03");
        assert_eq!(format_interval(3_722_999), "62:02");
    }

    #[test]
    fn cover_magic_bytes_override_missing_or_incorrect_mime() {
        let png = minimal_png();
        for mime in [None, Some(""), Some("application/octet-stream"), Some("image/jpeg")] {
            assert_eq!(mime_type_from_str(mime, &png), Some(MimeType::Png));
        }
        for (bytes, expected) in [
            (&b"\xFF\xD8\xFFjpeg"[..], MimeType::Jpeg),
            (&b"RIFF\x00\x00\x00\x00WEBP"[..], MimeType::Unknown("image/webp".into())),
            (&b"GIF87a"[..], MimeType::Gif),
            (&b"GIF89a"[..], MimeType::Gif),
        ] {
            assert_eq!(mime_type_from_str(None, bytes), Some(expected.clone()));
            assert_eq!(mime_type_from_str(Some("image/png"), bytes), Some(expected));
        }
        for bytes in [&b""[..], &b"RIFF"[..], &b"RIFF\x00\x00\x00\x00WAVE"[..]] {
            assert_eq!(mime_type_from_str(None, bytes), None);
        }
        assert_eq!(mime_type_from_str(Some(" image/jpeg "), b"unknown"), Some(MimeType::Jpeg));
    }

    #[test]
    fn png_cover_is_tagged_as_png_with_missing_or_wrong_jpeg_mime() {
        for mime in [None, Some("image/jpeg")] {
            let path = unique_temp_file("png_mime.wav");
            build_minimal_wav(&path, 8);
            let png = minimal_png();
            let input = WriteAudioTagsInput {
                file_path: path.to_string_lossy().into_owned(),
                title: None,
                artist: None,
                album: None,
                lyric: None,
                cover_bytes: Some(png.clone()),
                cover_mime: mime.map(str::to_string),
            };
            write_audio_tags(&input).expect("write mislabeled PNG cover");
            let tagged_file = lofty::read_from_path(&path).unwrap();
            let pic = &pick_tag(&tagged_file).unwrap().pictures()[0];
            assert_eq!(pic.mime_type(), Some(&MimeType::Png));
            assert_eq!(pic.data(), png);
            assert!(read_embedded_pic_data_url(&path)
                .unwrap()
                .unwrap()
                .starts_with("data:image/png;base64,"));
            let _ = fs::remove_file(&path);
        }
    }

    #[test]
    fn wav_or_flac_tag_write_and_read_roundtrip() {
        let path = unique_temp_file("roundtrip.wav");
        build_minimal_wav(&path, 8000); // 1 second of silence
        let png = minimal_png();
        let lrc = "[00:00.00]Hello world\n[00:01.00]Second line";

        let input = WriteAudioTagsInput {
            file_path: path.to_string_lossy().to_string(),
            title: Some("测试标题".to_string()),
            artist: Some("测试歌手".to_string()),
            album: Some("测试专辑".to_string()),
            lyric: Some(lrc.to_string()),
            cover_bytes: Some(png.clone()),
            cover_mime: Some("image/png".to_string()),
        };
        write_audio_tags(&input).expect("wav tag write should succeed");

        let meta = read_local_meta(&path).unwrap();
        assert_eq!(meta.name, "测试标题");
        assert_eq!(meta.singer, "测试歌手");
        assert_eq!(meta.album_name, "测试专辑");
        assert_eq!(meta.ext, "wav");
        assert!(meta.file_size > 0);
        assert_eq!(meta.interval, "00:01");
        assert_eq!(meta.duration_ms, 1000);

        let lyric = read_embedded_lyric(&path).unwrap();
        assert_eq!(lyric.as_deref(), Some(lrc));

        let pic = read_embedded_pic_data_url(&path).unwrap();
        let pic = pic.expect("expected embedded cover data url");
        let prefix = "data:image/png;base64,";
        assert!(
            pic.starts_with(prefix),
            "unexpected prefix: {}",
            &pic[..pic.len().min(40)]
        );
        let decoded = BASE64.decode(&pic[prefix.len()..]).unwrap();
        assert_eq!(decoded, png);

        let _ = fs::remove_file(&path);
    }

    #[test]
    fn scan_local_dir_finds_supported_audio_files() {
        let root = unique_temp_file("scan_root");
        let nested = root.join("nested");
        let hidden = root.join(".hidden");
        let hidden_nested = nested.join(".hiddenchild");
        fs::create_dir_all(&hidden).unwrap();
        fs::create_dir_all(&hidden_nested).unwrap();
        fs::create_dir_all(&nested).unwrap();

        let wav_a = root.join("a_song.wav");
        let wav_b = root.join("B_song.FLAC");
        let txt = root.join("notes.txt");
        let nested_mp3 = nested.join("c_track.mp3");
        let hidden_mp3 = hidden.join("hidden.mp3");
        let hidden_nested_mp3 = hidden_nested.join("deep_hidden.mp3");

        build_minimal_wav(&wav_a, 8);
        build_minimal_wav(&wav_b, 8);
        build_minimal_wav(&nested_mp3, 8);
        build_minimal_wav(&hidden_mp3, 8);
        build_minimal_wav(&hidden_nested_mp3, 8);
        fs::write(&txt, b"not audio").unwrap();

        let flat = scan_local_dir(&root, false, 100).unwrap();
        let flat_names: Vec<String> = flat
            .iter()
            .map(|m| Path::new(&m.path).file_name().unwrap().to_string_lossy().to_string())
            .collect();
        assert_eq!(flat_names, vec!["B_song.FLAC", "a_song.wav"]);
        assert!(flat.iter().all(|m| m.ext == "wav" || m.ext == "flac"));

        let rec = scan_local_dir(&root, true, 100).unwrap();
        let rec_names: Vec<String> = rec
            .iter()
            .map(|m| Path::new(&m.path).file_name().unwrap().to_string_lossy().to_string())
            .collect();
        assert!(rec_names.contains(&"c_track.mp3".to_string()));
        assert!(rec_names.contains(&"a_song.wav".to_string()));
        assert!(rec_names.contains(&"B_song.FLAC".to_string()));
        assert!(!rec_names.iter().any(|n| n.ends_with(".txt")));
        assert!(!rec_names.contains(&"hidden.mp3".to_string()));
        assert!(!rec_names.contains(&"deep_hidden.mp3".to_string()));

        let limited = scan_local_dir(&root, true, 1).unwrap();
        assert_eq!(limited.len(), 1);

        assert!(scan_local_dir(&root.join("does_not_exist"), true, 10).is_err());

        let _ = fs::remove_dir_all(&root);
    }
}
