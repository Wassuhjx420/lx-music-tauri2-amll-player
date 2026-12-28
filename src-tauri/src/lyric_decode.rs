use base64::engine::general_purpose::STANDARD as B64;
use base64::Engine;
use encoding_rs::GB18030;
use flate2::read::ZlibDecoder;
use flate2::{Decompress, FlushDecompress, Status};
use serde::Serialize;
use serde_json::Value;
use std::io::Read;

#[derive(Debug, Serialize)]
pub struct KrcLyricResult {
    pub lyric: String,
    pub tlyric: String,
    pub rlyric: String,
    pub lxlyric: String,
}

#[derive(Debug, Serialize)]
pub struct QrcLyricResult {
    pub lyric: String,
    pub tlyric: String,
    pub rlyric: String,
}

const KRC_KEY: [u8; 16] = [
    0x40, 0x47, 0x61, 0x77, 0x5e, 0x32, 0x74, 0x47, 0x51, 0x36, 0x31, 0x2d, 0xce, 0xd2, 0x6e, 0x69,
];

const KW_KEY: &[u8] = b"yeelion";

const QRC_KEY: &[u8; 24] = b"!@#)(*$%123ZXC!@!@#)(NHL";

fn decode_html_entities(input: &str) -> String {
    if !input.contains('&') {
        return input.to_string();
    }
    let mut out = String::with_capacity(input.len());
    let bytes = input.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'&' {
            if let Some(semi) = input[i..].find(';').filter(|&p| p <= 12) {
                let entity = &input[i + 1..i + semi];
                let replaced = match entity {
                    "amp" => Some('&'),
                    "lt" => Some('<'),
                    "gt" => Some('>'),
                    "quot" => Some('"'),
                    "apos" => Some('\''),
                    "nbsp" => Some('\u{00a0}'),
                    _ if entity.starts_with("#x") || entity.starts_with("#X") => {
                        u32::from_str_radix(&entity[2..], 16)
                            .ok()
                            .and_then(char::from_u32)
                    }
                    _ if entity.starts_with('#') => entity[1..].parse::<u32>().ok().and_then(char::from_u32),
                    _ => None,
                };
                if let Some(ch) = replaced {
                    out.push(ch);
                    i += semi + 1;
                    continue;
                }
            }
        }
        let ch = input[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

fn format_krc_time(ms: u64) -> String {
    let ms_part = ms % 1000;
    let total_sec = ms / 1000;
    let m = total_sec / 60;
    let s = total_sec % 60;
    format!("{m:02}:{s:02}.{ms_part:03}")
}

fn inflate_zlib_tolerant(input: &[u8]) -> Result<Vec<u8>, String> {
    let mut d = ZlibDecoder::new(input);
    let mut out = Vec::new();
    match d.read_to_end(&mut out) {
        Ok(_) => Ok(out),
        Err(e) => {
            // Fallback streaming decompress with Sync flush for truncated QRC zlib streams
            let mut decomp = Decompress::new(true);
            let mut buf = vec![0u8; 64 * 1024];
            let mut out2 = Vec::new();
            let mut offset = 0usize;
            loop {
                let before_in = decomp.total_in();
                let before_out = decomp.total_out();
                let status = decomp
                    .decompress(&input[offset..], &mut buf, FlushDecompress::Sync)
                    .map_err(|_| format!("zlib inflate failed: {e}"))?;
                let consumed = (decomp.total_in() - before_in) as usize;
                let produced = (decomp.total_out() - before_out) as usize;
                if produced > 0 {
                    out2.extend_from_slice(&buf[..produced]);
                }
                offset += consumed;
                match status {
                    Status::StreamEnd => return Ok(out2),
                    Status::Ok | Status::BufError => {
                        if offset >= input.len() || (consumed == 0 && produced == 0) {
                            if !out2.is_empty() {
                                return Ok(out2);
                            }
                            return Err(format!("zlib inflate failed: {e}"));
                        }
                    }
                }
            }
        }
    }
}

#[tauri::command]
pub fn decode_krc(data: String) -> Result<KrcLyricResult, String> {
    if data.is_empty() {
        return Ok(KrcLyricResult {
            lyric: String::new(),
            tlyric: String::new(),
            rlyric: String::new(),
            lxlyric: String::new(),
        });
    }

    let raw = B64
        .decode(data.trim())
        .map_err(|e| format!("KRC base64 decode error: {e}"))?;
    if raw.len() <= 4 {
        return Err("KRC payload too short".to_string());
    }
    let mut xored = raw[4..].to_vec();
    for (i, b) in xored.iter_mut().enumerate() {
        *b ^= KRC_KEY[i % 16];
    }

    let inflated = inflate_zlib_tolerant(&xored)?;
    let mut s = String::from_utf8_lossy(&inflated).replace('\r', "");

    // Strip leading `...[id:$...]\n`
    if let Some(id_pos) = s.find("[id:$") {
        if let Some(nl_offset) = s[id_pos..].find('\n') {
            let line_end = id_pos + nl_offset + 1;
            if !s[..id_pos].contains('\n') {
                s = s[line_end..].to_string();
            }
        }
    }

    let mut rlyric_items: Option<Vec<Vec<String>>> = None;
    let mut tlyric_items: Option<Vec<Vec<String>>> = None;

    if let Some(lang_start) = s.find("[language:") {
        if let Some(rel_end) = s[lang_start..].find(']') {
            let b64_part = &s[lang_start + 10..lang_start + rel_end];
            if let Ok(json_bytes) = B64.decode(b64_part) {
                if let Ok(val) = serde_json::from_slice::<Value>(&json_bytes) {
                    if let Some(contents) = val.get("content").and_then(|v| v.as_array()) {
                        for item in contents {
                            let item_type = item.get("type").and_then(|v| v.as_i64());
                            let lyric_content = item.get("lyricContent").and_then(|v| v.as_array());
                            if let Some(lines) = lyric_content {
                                let parsed: Vec<Vec<String>> = lines
                                    .iter()
                                    .map(|line| {
                                        line.as_array()
                                            .map(|arr| {
                                                arr.iter()
                                                    .filter_map(|x| x.as_str().map(|s| s.to_string()))
                                                    .collect()
                                            })
                                            .unwrap_or_default()
                                    })
                                    .collect();
                                match item_type {
                                    Some(0) => rlyric_items = Some(parsed),
                                    Some(1) => tlyric_items = Some(parsed),
                                    _ => {}
                                }
                            }
                        }
                    }
                }
            }
            let remove_end = if s.as_bytes().get(lang_start + rel_end + 1) == Some(&b'\n') {
                lang_start + rel_end + 2
            } else {
                lang_start + rel_end + 1
            };
            s.replace_range(lang_start..remove_end, "");
        }
    }

    let mut r_lines: Vec<String> = Vec::new();
    let mut t_lines: Vec<String> = Vec::new();
    let mut lx_lines: Vec<String> = Vec::new();
    let mut line_idx = 0usize;

    for line in s.split('\n') {
        if let Some(rest) = line.strip_prefix('[') {
            if let Some(close) = rest.find(']') {
                let tag = &rest[..close];
                if let Some((start_str, dur_str)) = tag.split_once(',') {
                    if let (Ok(start_ms), Ok(_dur_ms)) =
                        (start_str.parse::<u64>(), dur_str.parse::<u64>())
                    {
                        let time_fmt = format_krc_time(start_ms);
                        if let Some(ref r_vec) = rlyric_items {
                            let joined = r_vec
                                .get(line_idx)
                                .map(|v| v.join(""))
                                .unwrap_or_default();
                            r_lines.push(format!("[{time_fmt}]{joined}"));
                        }
                        if let Some(ref t_vec) = tlyric_items {
                            let joined = t_vec
                                .get(line_idx)
                                .map(|v| v.join(""))
                                .unwrap_or_default();
                            t_lines.push(format!("[{time_fmt}]{joined}"));
                        }
                        line_idx += 1;

                        let body = &rest[close + 1..];
                        let body_fixed = strip_third_word_param(body);
                        lx_lines.push(format!("[{time_fmt}]{body_fixed}"));
                        continue;
                    }
                }
            }
        }
        lx_lines.push(line.to_string());
    }

    let lxlyric = decode_html_entities(&lx_lines.join("\n"));
    let lyric = strip_word_tags(&lxlyric);
    let rlyric = decode_html_entities(&r_lines.join("\n"));
    let tlyric = decode_html_entities(&t_lines.join("\n"));

    Ok(KrcLyricResult {
        lyric,
        tlyric,
        rlyric,
        lxlyric,
    })
}

fn strip_third_word_param(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let bytes = line.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'<' {
            if let Some(rel_end) = line[i + 1..].find('>') {
                let inner = &line[i + 1..i + 1 + rel_end];
                let parts: Vec<&str> = inner.split(',').collect();
                if parts.len() == 3 && parts.iter().all(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit())) {
                    out.push('<');
                    out.push_str(parts[0]);
                    out.push(',');
                    out.push_str(parts[1]);
                    out.push('>');
                    i += rel_end + 2;
                    continue;
                }
            }
        }
        let ch = line[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

fn strip_word_tags(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let bytes = line.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'<' {
            if let Some(rel_end) = line[i + 1..].find('>') {
                let inner = &line[i + 1..i + 1 + rel_end];
                if let Some((a, b)) = inner.split_once(',') {
                    if !a.is_empty()
                        && !b.is_empty()
                        && a.bytes().all(|c| c.is_ascii_digit())
                        && b.bytes().all(|c| c.is_ascii_digit())
                    {
                        i += rel_end + 2;
                        continue;
                    }
                }
            }
        }
        let ch = line[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

pub fn decode_kw_lyric_internal(lrc_base64: &str, is_get_lyricx: bool) -> Result<String, String> {
    let buf = B64
        .decode(lrc_base64.trim())
        .map_err(|e| format!("KW base64 decode error: {e}"))?;

    if !buf.starts_with(b"tp=content") {
        return Ok(String::new());
    }

    let header_end = buf
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .ok_or_else(|| "KW missing header separator".to_string())?;
    let lrc_data = inflate_zlib_tolerant(&buf[header_end + 4..])?;

    let decoded = if !is_get_lyricx {
        let (cow, _, _) = GB18030.decode(&lrc_data);
        cow.into_owned()
    } else {
        let lrc_b64 = String::from_utf8_lossy(&lrc_data);
        let mut xored = B64
            .decode(lrc_b64.trim())
            .map_err(|e| format!("KW lyricx inner base64 error: {e}"))?;
        let key_len = KW_KEY.len();
        for (i, b) in xored.iter_mut().enumerate() {
            *b ^= KW_KEY[i % key_len];
        }
        let (cow, _, _) = GB18030.decode(&xored);
        cow.into_owned()
    };

    Ok(B64.encode(decoded.as_bytes()))
}

// =========================================================================
// QQ Music QRC Non-Standard DES / 3DES Variant
// (Matches qrc_decode.node bit-for-bit: S2[23]=15, S4[53]=10,
//  KEY_COMPRESSION[j] - 27, inversePermutation word-swap [3,2,1,0,7,6,5,4])
// =========================================================================

const QRC_SBOX: [[u8; 64]; 8] = [
    [
        14, 4, 13, 1, 2, 15, 11, 8, 3, 10, 6, 12, 5, 9, 0, 7, 0, 15, 7, 4, 14, 2, 13, 1, 10, 6, 12,
        11, 9, 5, 3, 8, 4, 1, 14, 8, 13, 6, 2, 11, 15, 12, 9, 7, 3, 10, 5, 0, 15, 12, 8, 2, 4, 9, 1,
        7, 5, 11, 3, 14, 10, 0, 6, 13,
    ],
    [
        15, 1, 8, 14, 6, 11, 3, 4, 9, 7, 2, 13, 12, 0, 5, 10, 3, 13, 4, 7, 15, 2, 8, 15, 12, 0, 1,
        10, 6, 9, 11, 5, 0, 14, 7, 11, 10, 4, 13, 1, 5, 8, 12, 6, 9, 3, 2, 15, 13, 8, 10, 1, 3, 15,
        4, 2, 11, 6, 7, 12, 0, 5, 14, 9,
    ],
    [
        10, 0, 9, 14, 6, 3, 15, 5, 1, 13, 12, 7, 11, 4, 2, 8, 13, 7, 0, 9, 3, 4, 6, 10, 2, 8, 5,
        14, 12, 11, 15, 1, 13, 6, 4, 9, 8, 15, 3, 0, 11, 1, 2, 12, 5, 10, 14, 7, 1, 10, 13, 0, 6,
        9, 8, 7, 4, 15, 14, 3, 11, 5, 2, 12,
    ],
    [
        7, 13, 14, 3, 0, 6, 9, 10, 1, 2, 8, 5, 11, 12, 4, 15, 13, 8, 11, 5, 6, 15, 0, 3, 4, 7, 2,
        12, 1, 10, 14, 9, 10, 6, 9, 0, 12, 11, 7, 13, 15, 1, 3, 14, 5, 2, 8, 4, 3, 15, 0, 6, 10,
        10, 13, 8, 9, 4, 5, 11, 12, 7, 2, 14,
    ],
    [
        2, 12, 4, 1, 7, 10, 11, 6, 8, 5, 3, 15, 13, 0, 14, 9, 14, 11, 2, 12, 4, 7, 13, 1, 5, 0, 15,
        10, 3, 9, 8, 6, 4, 2, 1, 11, 10, 13, 7, 8, 15, 9, 12, 5, 6, 3, 0, 14, 11, 8, 12, 7, 1, 14,
        2, 13, 6, 15, 0, 9, 10, 4, 5, 3,
    ],
    [
        12, 1, 10, 15, 9, 2, 6, 8, 0, 13, 3, 4, 14, 7, 5, 11, 10, 15, 4, 2, 7, 12, 9, 5, 6, 1, 13,
        14, 0, 11, 3, 8, 9, 14, 15, 5, 2, 8, 12, 3, 7, 0, 4, 10, 1, 13, 11, 6, 4, 3, 2, 12, 9, 5,
        15, 10, 11, 14, 1, 7, 6, 0, 8, 13,
    ],
    [
        4, 11, 2, 14, 15, 0, 8, 13, 3, 12, 9, 7, 5, 10, 6, 1, 13, 0, 11, 7, 4, 9, 1, 10, 14, 3, 5,
        12, 2, 15, 8, 6, 1, 4, 11, 13, 12, 3, 7, 14, 10, 15, 6, 8, 0, 5, 9, 2, 6, 11, 13, 8, 1, 4,
        10, 7, 9, 5, 0, 15, 14, 2, 3, 12,
    ],
    [
        13, 2, 8, 4, 6, 15, 11, 1, 10, 9, 3, 14, 5, 0, 12, 7, 1, 15, 13, 8, 10, 3, 7, 4, 12, 5, 6,
        11, 0, 14, 9, 2, 7, 11, 4, 1, 9, 12, 14, 2, 0, 6, 10, 13, 15, 3, 5, 8, 2, 1, 14, 7, 4, 10,
        8, 13, 15, 12, 9, 0, 3, 5, 6, 11,
    ],
];

const KEY_RND_SHIFT: [u32; 16] = [1, 1, 2, 2, 2, 2, 2, 2, 1, 2, 2, 2, 2, 2, 2, 1];
const KEY_PERM_C: [usize; 28] = [
    56, 48, 40, 32, 24, 16, 8, 0, 57, 49, 41, 33, 25, 17, 9, 1, 58, 50, 42, 34, 26, 18, 10, 2, 59,
    51, 43, 35,
];
const KEY_PERM_D: [usize; 28] = [
    62, 54, 46, 38, 30, 22, 14, 6, 61, 53, 45, 37, 29, 21, 13, 5, 60, 52, 44, 36, 28, 20, 12, 4,
    27, 19, 11, 3,
];
const KEY_COMPRESSION: [usize; 48] = [
    13, 16, 10, 23, 0, 4, 2, 27, 14, 5, 20, 9, 22, 18, 11, 3, 25, 7, 15, 6, 26, 19, 12, 1, 40, 51,
    30, 36, 46, 54, 29, 39, 50, 44, 32, 47, 43, 48, 38, 55, 33, 52, 45, 41, 49, 35, 28, 31,
];

#[inline]
fn bitnum(a: &[u8; 8], b: usize, c: usize) -> u32 {
    let idx = (b / 32) * 4 + 3 - ((b % 32) / 8);
    (((a[idx] >> (7 - (b % 8))) & 1) as u32) << c
}

#[inline]
fn bitnum_intr(a: u32, b: usize, c: usize) -> u32 {
    ((a >> (31 - b)) & 1) << c
}

#[inline]
fn bitnum_intl(a: u32, b: usize, c: usize) -> u32 {
    ((a << b) & 0x8000_0000) >> c
}

#[inline]
fn sbox_bit(a: u8) -> usize {
    ((a & 32) | ((a & 31) >> 1) | ((a & 1) << 4)) as usize
}

fn initial_permutation(input: &[u8; 8]) -> (u32, u32) {
    let s0 = bitnum(input, 57, 31)
        | bitnum(input, 49, 30)
        | bitnum(input, 41, 29)
        | bitnum(input, 33, 28)
        | bitnum(input, 25, 27)
        | bitnum(input, 17, 26)
        | bitnum(input, 9, 25)
        | bitnum(input, 1, 24)
        | bitnum(input, 59, 23)
        | bitnum(input, 51, 22)
        | bitnum(input, 43, 21)
        | bitnum(input, 35, 20)
        | bitnum(input, 27, 19)
        | bitnum(input, 19, 18)
        | bitnum(input, 11, 17)
        | bitnum(input, 3, 16)
        | bitnum(input, 61, 15)
        | bitnum(input, 53, 14)
        | bitnum(input, 45, 13)
        | bitnum(input, 37, 12)
        | bitnum(input, 29, 11)
        | bitnum(input, 21, 10)
        | bitnum(input, 13, 9)
        | bitnum(input, 5, 8)
        | bitnum(input, 63, 7)
        | bitnum(input, 55, 6)
        | bitnum(input, 47, 5)
        | bitnum(input, 39, 4)
        | bitnum(input, 31, 3)
        | bitnum(input, 23, 2)
        | bitnum(input, 15, 1)
        | bitnum(input, 7, 0);

    let s1 = bitnum(input, 56, 31)
        | bitnum(input, 48, 30)
        | bitnum(input, 40, 29)
        | bitnum(input, 32, 28)
        | bitnum(input, 24, 27)
        | bitnum(input, 16, 26)
        | bitnum(input, 8, 25)
        | bitnum(input, 0, 24)
        | bitnum(input, 58, 23)
        | bitnum(input, 50, 22)
        | bitnum(input, 42, 21)
        | bitnum(input, 34, 20)
        | bitnum(input, 26, 19)
        | bitnum(input, 18, 18)
        | bitnum(input, 10, 17)
        | bitnum(input, 2, 16)
        | bitnum(input, 60, 15)
        | bitnum(input, 52, 14)
        | bitnum(input, 44, 13)
        | bitnum(input, 36, 12)
        | bitnum(input, 28, 11)
        | bitnum(input, 20, 10)
        | bitnum(input, 12, 9)
        | bitnum(input, 4, 8)
        | bitnum(input, 62, 7)
        | bitnum(input, 54, 6)
        | bitnum(input, 46, 5)
        | bitnum(input, 38, 4)
        | bitnum(input, 30, 3)
        | bitnum(input, 22, 2)
        | bitnum(input, 14, 1)
        | bitnum(input, 6, 0);

    (s0, s1)
}

fn inverse_permutation(s0: u32, s1: u32) -> [u8; 8] {
    let mut out = [0u8; 8];
    out[3] = (bitnum_intr(s1, 7, 7)
        | bitnum_intr(s0, 7, 6)
        | bitnum_intr(s1, 15, 5)
        | bitnum_intr(s0, 15, 4)
        | bitnum_intr(s1, 23, 3)
        | bitnum_intr(s0, 23, 2)
        | bitnum_intr(s1, 31, 1)
        | bitnum_intr(s0, 31, 0)) as u8;
    out[2] = (bitnum_intr(s1, 6, 7)
        | bitnum_intr(s0, 6, 6)
        | bitnum_intr(s1, 14, 5)
        | bitnum_intr(s0, 14, 4)
        | bitnum_intr(s1, 22, 3)
        | bitnum_intr(s0, 22, 2)
        | bitnum_intr(s1, 30, 1)
        | bitnum_intr(s0, 30, 0)) as u8;
    out[1] = (bitnum_intr(s1, 5, 7)
        | bitnum_intr(s0, 5, 6)
        | bitnum_intr(s1, 13, 5)
        | bitnum_intr(s0, 13, 4)
        | bitnum_intr(s1, 21, 3)
        | bitnum_intr(s0, 21, 2)
        | bitnum_intr(s1, 29, 1)
        | bitnum_intr(s0, 29, 0)) as u8;
    out[0] = (bitnum_intr(s1, 4, 7)
        | bitnum_intr(s0, 4, 6)
        | bitnum_intr(s1, 12, 5)
        | bitnum_intr(s0, 12, 4)
        | bitnum_intr(s1, 20, 3)
        | bitnum_intr(s0, 20, 2)
        | bitnum_intr(s1, 28, 1)
        | bitnum_intr(s0, 28, 0)) as u8;
    out[7] = (bitnum_intr(s1, 3, 7)
        | bitnum_intr(s0, 3, 6)
        | bitnum_intr(s1, 11, 5)
        | bitnum_intr(s0, 11, 4)
        | bitnum_intr(s1, 19, 3)
        | bitnum_intr(s0, 19, 2)
        | bitnum_intr(s1, 27, 1)
        | bitnum_intr(s0, 27, 0)) as u8;
    out[6] = (bitnum_intr(s1, 2, 7)
        | bitnum_intr(s0, 2, 6)
        | bitnum_intr(s1, 10, 5)
        | bitnum_intr(s0, 10, 4)
        | bitnum_intr(s1, 18, 3)
        | bitnum_intr(s0, 18, 2)
        | bitnum_intr(s1, 26, 1)
        | bitnum_intr(s0, 26, 0)) as u8;
    out[5] = (bitnum_intr(s1, 1, 7)
        | bitnum_intr(s0, 1, 6)
        | bitnum_intr(s1, 9, 5)
        | bitnum_intr(s0, 9, 4)
        | bitnum_intr(s1, 17, 3)
        | bitnum_intr(s0, 17, 2)
        | bitnum_intr(s1, 25, 1)
        | bitnum_intr(s0, 25, 0)) as u8;
    out[4] = (bitnum_intr(s1, 0, 7)
        | bitnum_intr(s0, 0, 6)
        | bitnum_intr(s1, 8, 5)
        | bitnum_intr(s0, 8, 4)
        | bitnum_intr(s1, 16, 3)
        | bitnum_intr(s0, 16, 2)
        | bitnum_intr(s1, 24, 1)
        | bitnum_intr(s0, 24, 0)) as u8;
    out
}

fn des_f(state: u32, key: &[u8; 6]) -> u32 {
    let t1 = bitnum_intl(state, 31, 0)
        | ((state & 0xf000_0000) >> 1)
        | bitnum_intl(state, 4, 5)
        | bitnum_intl(state, 3, 6)
        | ((state & 0x0f00_0000) >> 3)
        | bitnum_intl(state, 8, 11)
        | bitnum_intl(state, 7, 12)
        | ((state & 0x00f0_0000) >> 5)
        | bitnum_intl(state, 12, 17)
        | bitnum_intl(state, 11, 18)
        | ((state & 0x000f_0000) >> 7)
        | bitnum_intl(state, 16, 23);

    let t2 = bitnum_intl(state, 15, 0)
        | ((state & 0x0000_f000) << 15)
        | bitnum_intl(state, 20, 5)
        | bitnum_intl(state, 19, 6)
        | ((state & 0x0000_0f00) << 13)
        | bitnum_intl(state, 24, 11)
        | bitnum_intl(state, 23, 12)
        | ((state & 0x0000_00f0) << 11)
        | bitnum_intl(state, 28, 17)
        | bitnum_intl(state, 27, 18)
        | ((state & 0x0000_000f) << 9)
        | bitnum_intl(state, 0, 23);

    let lrg = [
        ((t1 >> 24) as u8) ^ key[0],
        ((t1 >> 16) as u8) ^ key[1],
        ((t1 >> 8) as u8) ^ key[2],
        ((t2 >> 24) as u8) ^ key[3],
        ((t2 >> 16) as u8) ^ key[4],
        ((t2 >> 8) as u8) ^ key[5],
    ];

    let s = ((QRC_SBOX[0][sbox_bit(lrg[0] >> 2)] as u32) << 28)
        | ((QRC_SBOX[1][sbox_bit(((lrg[0] & 0x03) << 4) | (lrg[1] >> 4))] as u32) << 24)
        | ((QRC_SBOX[2][sbox_bit(((lrg[1] & 0x0f) << 2) | (lrg[2] >> 6))] as u32) << 20)
        | ((QRC_SBOX[3][sbox_bit(lrg[2] & 0x3f)] as u32) << 16)
        | ((QRC_SBOX[4][sbox_bit(lrg[3] >> 2)] as u32) << 12)
        | ((QRC_SBOX[5][sbox_bit(((lrg[3] & 0x03) << 4) | (lrg[4] >> 4))] as u32) << 8)
        | ((QRC_SBOX[6][sbox_bit(((lrg[4] & 0x0f) << 2) | (lrg[5] >> 6))] as u32) << 4)
        | (QRC_SBOX[7][sbox_bit(lrg[5] & 0x3f)] as u32);

    bitnum_intl(s, 15, 0)
        | bitnum_intl(s, 6, 1)
        | bitnum_intl(s, 19, 2)
        | bitnum_intl(s, 20, 3)
        | bitnum_intl(s, 28, 4)
        | bitnum_intl(s, 11, 5)
        | bitnum_intl(s, 27, 6)
        | bitnum_intl(s, 16, 7)
        | bitnum_intl(s, 0, 8)
        | bitnum_intl(s, 14, 9)
        | bitnum_intl(s, 22, 10)
        | bitnum_intl(s, 25, 11)
        | bitnum_intl(s, 4, 12)
        | bitnum_intl(s, 17, 13)
        | bitnum_intl(s, 30, 14)
        | bitnum_intl(s, 9, 15)
        | bitnum_intl(s, 1, 16)
        | bitnum_intl(s, 7, 17)
        | bitnum_intl(s, 23, 18)
        | bitnum_intl(s, 13, 19)
        | bitnum_intl(s, 31, 20)
        | bitnum_intl(s, 26, 21)
        | bitnum_intl(s, 2, 22)
        | bitnum_intl(s, 8, 23)
        | bitnum_intl(s, 18, 24)
        | bitnum_intl(s, 12, 25)
        | bitnum_intl(s, 29, 26)
        | bitnum_intl(s, 5, 27)
        | bitnum_intl(s, 21, 28)
        | bitnum_intl(s, 10, 29)
        | bitnum_intl(s, 3, 30)
        | bitnum_intl(s, 24, 31)
}

fn key_schedule(key: &[u8; 8], decrypt: bool) -> [[u8; 6]; 16] {
    let mut schedule = [[0u8; 6]; 16];
    let mut c = 0u32;
    let mut d = 0u32;
    for i in 0..28 {
        c |= bitnum(key, KEY_PERM_C[i], 31 - i);
        d |= bitnum(key, KEY_PERM_D[i], 31 - i);
    }
    for i in 0..16 {
        let shift = KEY_RND_SHIFT[i];
        c = ((c << shift) | (c >> (28 - shift))) & 0xffff_fff0;
        d = ((d << shift) | (d >> (28 - shift))) & 0xffff_fff0;
        let to_gen = if decrypt { 15 - i } else { i };
        for j in 0..24 {
            schedule[to_gen][j / 8] |= bitnum_intr(c, KEY_COMPRESSION[j], 7 - (j % 8)) as u8;
        }
        for j in 24..48 {
            schedule[to_gen][j / 8] |= bitnum_intr(d, KEY_COMPRESSION[j] - 27, 7 - (j % 8)) as u8;
        }
    }
    schedule
}

fn des_crypt(input: &[u8; 8], schedule: &[[u8; 6]; 16]) -> [u8; 8] {
    let (mut s0, mut s1) = initial_permutation(input);
    for i in 0..15 {
        let prev = s1;
        s1 = des_f(s1, &schedule[i]) ^ s0;
        s0 = prev;
    }
    s0 = des_f(s1, &schedule[15]) ^ s0;
    inverse_permutation(s0, s1)
}

pub fn qrc_triple_des_decrypt(data: &[u8]) -> Vec<u8> {
    let k1: [u8; 8] = QRC_KEY[16..24].try_into().unwrap();
    let k2: [u8; 8] = QRC_KEY[8..16].try_into().unwrap();
    let k3: [u8; 8] = QRC_KEY[0..8].try_into().unwrap();
    let s1 = key_schedule(&k1, true);
    let s2 = key_schedule(&k2, false);
    let s3 = key_schedule(&k3, true);

    let mut out = Vec::with_capacity(data.len());
    for chunk in data.chunks(8) {
        let mut block = [0u8; 8];
        block[..chunk.len()].copy_from_slice(chunk);
        let b1 = des_crypt(&block, &s1);
        let b2 = des_crypt(&b1, &s2);
        let b3 = des_crypt(&b2, &s3);
        out.extend_from_slice(&b3);
    }
    out
}

fn decode_single_qrc(hex_str: &str) -> Result<String, String> {
    let trimmed = hex_str.trim();
    if trimmed.is_empty() {
        return Ok(String::new());
    }
    let bytes = hex::decode(trimmed).map_err(|e| format!("QRC hex decode error: {e}"))?;
    let decrypted = qrc_triple_des_decrypt(&bytes);
    let inflated = inflate_zlib_tolerant(&decrypted)?;
    Ok(String::from_utf8_lossy(&inflated).into_owned())
}

pub fn decode_qrc_internal(lrc: &str, tlrc: &str, rlrc: &str) -> Result<QrcLyricResult, String> {
    Ok(QrcLyricResult {
        lyric: decode_single_qrc(lrc)?,
        tlyric: decode_single_qrc(tlrc)?,
        rlyric: decode_single_qrc(rlrc)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use flate2::write::ZlibEncoder;
    use flate2::Compression;
    use std::io::Write;

    fn zlib_compress(data: &[u8]) -> Vec<u8> {
        let mut enc = ZlibEncoder::new(Vec::new(), Compression::default());
        enc.write_all(data).unwrap();
        enc.finish().unwrap()
    }

    fn krc_payload(plain: &str) -> String {
        let compressed = zlib_compress(plain.as_bytes());
        let mut raw = vec![0x01, 0x02, 0x03, 0x04];
        for (i, b) in compressed.iter().enumerate() {
            raw.push(b ^ KRC_KEY[i % KRC_KEY.len()]);
        }
        B64.encode(raw)
    }

    fn kw_payload(compressed_body: &[u8]) -> String {
        let mut buf = b"tp=content\r\nContent-Type: text/plain\r\n\r\n".to_vec();
        buf.extend_from_slice(compressed_body);
        B64.encode(buf)
    }

    #[test]
    fn qrc_des_matches_addon_vector() {
        let input = hex::decode("00000000000000001122334455667788").unwrap();
        let decrypted = qrc_triple_des_decrypt(&input);
        assert_eq!(hex::encode(decrypted), "d4f80aa34ca0b59c4ee8da7ee62c29b4");
    }

    #[test]
    fn qrc_des_pads_partial_final_block() {
        let full = hex::decode("000000000000000011").unwrap();
        let head = hex::decode("0000000000000000").unwrap();
        let padded_tail = hex::decode("1100000000000000").unwrap();
        let dec_full = qrc_triple_des_decrypt(&full);
        let dec_head = qrc_triple_des_decrypt(&head);
        let dec_tail = qrc_triple_des_decrypt(&padded_tail);
        assert_eq!(dec_full.len(), 16);
        assert_eq!(&dec_full[..8], &dec_head[..]);
        assert_eq!(&dec_full[8..], &dec_tail[..]);
    }

    #[test]
    fn decode_krc_valid_payload_decodes_lx_translation_and_romanization() {
        let lang_json = serde_json::json!({
            "content": [
                { "type": 1, "lyricContent": [["翻译一行"], ["翻译二行"]] },
                { "type": 0, "lyricContent": [["罗马一行"], ["罗马二行"]] }
            ]
        });
        let lang_b64 = B64.encode(lang_json.to_string());
        let plain = format!(
            "[id:$00000000]\n[language:{lang_b64}]\n[1000,500]<0,300,0>Hello <300,200,0>world\n[2000,500]<0,500,0>Second Don&apos;t line\n"
        );
        let res = decode_krc(krc_payload(&plain)).expect("valid KRC should decode");
        assert_eq!(res.lyric, "[00:01.000]Hello world\n[00:02.000]Second Don't line\n");
        assert_eq!(
            res.lxlyric,
            "[00:01.000]<0,300>Hello <300,200>world\n[00:02.000]<0,500>Second Don't line\n"
        );
        assert_eq!(res.tlyric, "[00:01.000]翻译一行\n[00:02.000]翻译二行");
        assert_eq!(res.rlyric, "[00:01.000]罗马一行\n[00:02.000]罗马二行");
    }

    #[test]
    fn decode_krc_handles_empty_short_and_malformed_payloads() {
        let empty = decode_krc(String::new()).expect("empty payload returns empty result");
        assert!(empty.lyric.is_empty());
        assert!(empty.lxlyric.is_empty());

        let bad_b64 = decode_krc("not base64!!!".to_string()).unwrap_err();
        assert!(bad_b64.contains("KRC base64 decode error"), "got: {bad_b64}");

        let too_short = decode_krc(B64.encode([1u8, 2, 3])).unwrap_err();
        assert!(too_short.contains("too short"), "got: {too_short}");

        // Valid base64 framing but garbage zlib after XOR.
        let garbage = B64.encode([0u8; 12]);
        let err = decode_krc(garbage).unwrap_err();
        assert!(err.contains("zlib inflate failed"), "got: {err}");
    }

    #[test]
    fn decode_krc_tolerates_malformed_language_block() {
        let plain = "[id:$1]\n[language:@@@notb64]\n[3000,200]<0,100>Line\n";
        let res = decode_krc(krc_payload(plain)).expect("malformed language tag must not fail decode");
        assert_eq!(res.lxlyric, "[00:03.000]<0,100>Line\n");
        assert_eq!(res.lyric, "[00:03.000]Line\n");
        assert!(res.tlyric.is_empty());
        assert!(res.rlyric.is_empty());
    }

    #[test]
    fn html_entity_and_word_tag_helpers_edge_cases() {
        assert_eq!(
            decode_html_entities("a&amp;b&lt;c&gt;d&quot;e&apos;f&#65;&#x42;&#x1F600;&nbsp;"),
            "a&b<c>d\"e'fAB😀\u{00a0}"
        );
        assert_eq!(decode_html_entities("plain text"), "plain text");
        assert_eq!(decode_html_entities("&bogus; & &amp"), "&bogus; & &amp");
        assert_eq!(decode_html_entities("中文&amp;测试 &amp; &lt;"), "中文&测试 & <");
        assert_eq!(
            decode_html_entities("&this_entity_is_way_too_long_to_match;"),
            "&this_entity_is_way_too_long_to_match;"
        );
        assert_eq!(decode_html_entities("&#x110000;"), "&#x110000;");

        assert_eq!(
            strip_third_word_param("<0,300,0>Hi <10,20,30>there <1,2>kept <a,b,c>also"),
            "<0,300>Hi <10,20>there <1,2>kept <a,b,c>also"
        );
        assert_eq!(strip_third_word_param("<0,300"), "<0,300");
        assert_eq!(strip_third_word_param("未闭合 < 测试"), "未闭合 < 测试");

        assert_eq!(
            strip_word_tags("[00:01.00]<0,300>Hello <300,200>world <1,2,3>raw"),
            "[00:01.00]Hello world <1,2,3>raw"
        );
        assert_eq!(strip_word_tags("no tags < here >"), "no tags < here >");
        assert_eq!(
            strip_word_tags("<123>x<,5>y<5,>z<a,b>w"),
            "<123>x<,5>y<5,>z<a,b>w"
        );
    }

    #[test]
    fn decode_kw_lyric_internal_variants_and_errors() {
        assert_eq!(decode_kw_lyric_internal("", false).unwrap(), "");
        let bad = decode_kw_lyric_internal("not base64!!", false).unwrap_err();
        assert!(bad.contains("KW base64 decode error"), "got: {bad}");

        let missing_sep = decode_kw_lyric_internal(&B64.encode(b"tp=content\r\nno-sep"), false)
            .unwrap_err();
        assert!(missing_sep.contains("missing header separator"), "got: {missing_sep}");

        let bad_zlib = decode_kw_lyric_internal(
            &B64.encode(b"tp=content\r\nContent-Type: text\r\n\r\nnot-zlib"),
            false,
        )
        .unwrap_err();
        assert!(bad_zlib.contains("zlib inflate failed"), "got: {bad_zlib}");

        // Plain GB18030 LRC payload.
        let (gb_plain, _, _) = GB18030.encode("测试歌词");
        let input = kw_payload(&zlib_compress(&gb_plain));
        let out = decode_kw_lyric_internal(&input, false).unwrap();
        assert_eq!(String::from_utf8(B64.decode(out).unwrap()).unwrap(), "测试歌词");

        // lyricx payload: zlib(base64(gb_bytes XOR KW_KEY)).
        let (gb_x, _, _) = GB18030.encode("歌词X");
        let mut xored = gb_x.into_owned();
        for (i, b) in xored.iter_mut().enumerate() {
            *b ^= KW_KEY[i % KW_KEY.len()];
        }
        let inner_b64 = B64.encode(&xored);
        let input_x = kw_payload(&zlib_compress(inner_b64.as_bytes()));
        let out_x = decode_kw_lyric_internal(&input_x, true).unwrap();
        assert_eq!(String::from_utf8(B64.decode(out_x).unwrap()).unwrap(), "歌词X");
    }

    #[test]
    fn decode_qrc_internal_empty_and_malformed_inputs() {
        let empty = decode_qrc_internal("  ", "", "").unwrap();
        assert!(empty.lyric.is_empty());
        assert!(empty.tlyric.is_empty());
        assert!(empty.rlyric.is_empty());

        let bad_hex = decode_qrc_internal("zz", "", "").unwrap_err();
        assert!(bad_hex.contains("QRC hex decode error"), "got: {bad_hex}");
        let odd_hex = decode_qrc_internal("abc", "", "").unwrap_err();
        assert!(odd_hex.contains("QRC hex decode error"), "got: {odd_hex}");

        // Decrypts to garbage bytes, which must fail zlib inflation without panicking.
        assert!(decode_qrc_internal("00", "", "").is_err());
    }

    #[test]
    fn inflate_zlib_tolerant_recovers_truncated_stream() {
        let data = b"hello world ".repeat(64);
        let compressed = zlib_compress(&data);
        let truncated = &compressed[..compressed.len() - 2];
        let out = inflate_zlib_tolerant(truncated)
            .expect("tolerant inflate should recover truncated stream body");
        assert_eq!(out, data);
    }
}
