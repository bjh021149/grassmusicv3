//! foobar2000 FPL (.fpl) 二进制播放列表与整轨 CD 索引解析模块。
//!
//! 支持解析：
//! 1. 独立分轨播放列表（Per-file Playlist）：直接记录每首音频的路径及标签元数据。
//! 2. 整轨唱片分段索引（Whole-track CD Index）：指向 CUE/整轨音频，并通过 `referenced_file` 与
//!    `referenced_offset`（CD 扇区时间 mm:ss:ff，1/75 秒）记录分轨起止区间。
//! 3. 逻辑曲目 URI 构建与解析：`<file_path>#track=<N>&start=<start>&end=<end>`

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use serde::{Deserialize, Serialize};

/// 逻辑分轨信息（区间与音轨号）
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SubtrackInfo {
    pub track_number: usize,
    pub start_seconds: f64,
    pub end_seconds: Option<f64>,
}

impl SubtrackInfo {
    #[inline]
    pub fn duration(&self) -> Option<f64> {
        self.end_seconds.map(|e| (e - self.start_seconds).max(0.0))
    }
}

/// 把物理音频路径与分轨区间组装成子轨唯一路径标识。
/// 格式：`<audio_path>#track=<N>&start=<start>&end=<end>`
pub fn build_subtrack_path(file_path: &Path, track_number: usize, start: f64, end: Option<f64>) -> String {
    let p = file_path.to_string_lossy().replace('\\', "/");
    if let Some(e) = end {
        format!("{p}#track={track_number}&start={start:.3}&end={e:.3}")
    } else {
        format!("{p}#track={track_number}&start={start:.3}")
    }
}

/// 解析路径中的分轨片段（若存在），返回 (真实物理文件路径, Option<SubtrackInfo>)
pub fn parse_subtrack_path(raw: &str) -> (PathBuf, Option<SubtrackInfo>) {
    if let Some((path_part, frag)) = raw.split_once('#') {
        if frag.contains("track=") || frag.contains("start=") {
            let mut track_number = 1;
            let mut start_seconds = 0.0;
            let mut end_seconds = None;

            for pair in frag.split('&') {
                if let Some((k, v)) = pair.split_once('=') {
                    match k {
                        "track" => track_number = v.parse().unwrap_or(1),
                        "start" => start_seconds = v.parse().unwrap_or(0.0),
                        "end" => end_seconds = v.parse().ok(),
                        _ => {}
                    }
                }
            }

            return (
                PathBuf::from(path_part),
                Some(SubtrackInfo {
                    track_number,
                    start_seconds,
                    end_seconds,
                }),
            );
        }
    }
    (PathBuf::from(raw), None)
}

/// FPL 播放列表中的单曲条目。
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct FplTrack {
    /// 音频文件或 CUE 文件的路径（已去除 `file://` 前缀）。
    pub file: String,
    /// 曲目时长（秒），取自 68 字节 chunk 的偏移 28..36 (f64 LE)。
    pub duration: Option<f64>,
    /// 键值元数据表（键名全小写归一化，例如 "title", "artist", "album", "referenced_file" 等）。
    pub attrs: HashMap<String, String>,
}

impl FplTrack {
    /// 获取指定属性值，不存在则返回空字符串。
    #[inline]
    pub fn get(&self, k: &str) -> &str {
        self.attrs.get(k).map(String::as_str).unwrap_or("")
    }

    /// 曲目标题
    pub fn title(&self) -> &str {
        self.get("title")
    }

    /// 艺术家
    pub fn artist(&self) -> &str {
        self.get("artist")
    }

    /// 专辑名
    pub fn album(&self) -> &str {
        self.get("album")
    }

    /// 音轨序号
    pub fn tracknumber(&self) -> Option<usize> {
        self.get("tracknumber").parse().ok()
    }

    /// 整轨关联音频文件提示（若此 FPL 条目代表整轨分轨切片）
    pub fn referenced_file(&self) -> Option<&str> {
        let s = self.get("referenced_file");
        if s.is_empty() { None } else { Some(s) }
    }

    /// 整轨切片偏移字符串（格式一般为 mm:ss:ff）
    pub fn referenced_offset(&self) -> Option<&str> {
        let s = self.get("referenced_offset");
        if s.is_empty() { None } else { Some(s) }
    }

    /// 计算分轨起始秒数；若无 offset 或者是普通单轨则返回 0.0
    pub fn start_seconds(&self) -> f64 {
        self.referenced_offset().and_then(cue_time).unwrap_or(0.0)
    }

    /// 是否是普通单轨文件（直接指向音频文件且无 referenced_offset）
    pub fn is_per_file_audio(&self) -> bool {
        let p = Path::new(&self.file);
        let ext = p.extension().and_then(|s| s.to_str()).unwrap_or("").to_ascii_lowercase();
        const COMMON_AUDIO: &[&str] = &[
            "flac", "wav", "mp3", "m4a", "aac", "ogg", "opus", "dsf", "dff", "ape", "alac", "aiff", "aif"
        ];
        COMMON_AUDIO.contains(&ext.as_str()) && self.referenced_offset().is_none()
    }
}

#[inline]
fn u32_at(b: &[u8], o: usize) -> Option<u32> {
    Some(u32::from_le_bytes([*b.get(o)?, *b.get(o + 1)?, *b.get(o + 2)?, *b.get(o + 3)?]))
}

#[inline]
fn f64_at(b: &[u8], o: usize) -> Option<f64> {
    let mut bytes = [0u8; 8];
    bytes.copy_from_slice(b.get(o..o + 8)?);
    let val = f64::from_le_bytes(bytes);
    if val.is_finite() && val >= 0.0 { Some(val) } else { None }
}

fn cstr_at(data: &[u8], off: usize) -> String {
    if off >= data.len() { return String::new(); }
    let end = data[off..].iter().position(|&x| x == 0)
        .map(|i| off + i).unwrap_or(data.len());
    String::from_utf8_lossy(&data[off..end]).into_owned()
}

/// 解析 foobar2000 FPL 二进制字节流。
pub fn parse_fpl(bytes: &[u8]) -> Vec<FplTrack> {
    const CHUNK: usize = 68;
    let mut p = 16usize; // 16B 签名

    let Some(data_sz) = u32_at(bytes, p).map(|v| v as usize) else { return Vec::new(); };
    p += 4;
    if p + data_sz > bytes.len() { return Vec::new(); }

    let data = &bytes[p..p + data_sz];
    p += data_sz;

    let Some(count) = u32_at(bytes, p) else { return Vec::new(); };
    p += 4;

    let mut out = Vec::with_capacity(count as usize);
    for _ in 0..count {
        if p + CHUNK > bytes.len() { break; }
        let chunk = &bytes[p..p + CHUNK];
        p += CHUNK;

        let file_ofz = u32_at(chunk, 4).unwrap_or(0) as usize;
        let duration = f64_at(chunk, 28);
        let keys_dex = u32_at(chunk, 52).unwrap_or(0);
        let primary  = u32_at(chunk, 56).unwrap_or(0) as usize;
        let second   = u32_at(chunk, 60).unwrap_or(0) as usize;
        let sec_off  = u32_at(chunk, 64).unwrap_or(0) as usize;

        let real = (keys_dex as usize).saturating_sub(3);
        let mut kr = Vec::with_capacity(real);
        for _ in 0..real {
            let Some(v) = u32_at(bytes, p) else { return out; };
            kr.push(v);
            p += 4;
        }
        let get = |i: usize| -> usize { kr.get(i).copied().unwrap_or(0) as usize };

        let mut attrs = HashMap::new();
        // 1. 主键表 (title, artist, album, tracknumber 等)
        for ii in (0..primary * 2).step_by(2) {
            let key = get(ii) as i64;
            let value_idx = (1 + key + (primary * 2) as i64) as usize;
            let name = cstr_at(data, get(ii + 1));
            if !name.is_empty() {
                attrs.insert(name.to_ascii_lowercase(), cstr_at(data, get(value_idx)));
            }
        }
        // 2. 次键表 (referenced_file, referenced_offset, pregap 等)
        for ii in (0..second * 2).step_by(2) {
            let name = cstr_at(data, get(ii + sec_off));
            if !name.is_empty() {
                attrs.insert(name.to_ascii_lowercase(), cstr_at(data, get(ii + 1 + sec_off)));
            }
        }

        let file = cstr_at(data, file_ofz)
            .trim_start_matches("file://")
            .trim()
            .to_owned();

        out.push(FplTrack { file, duration, attrs });
    }
    out
}

/// 读取并解析本地 .fpl 文件。
pub fn parse_fpl_file<P: AsRef<Path>>(path: P) -> std::io::Result<Vec<FplTrack>> {
    let bytes = fs::read(path)?;
    Ok(parse_fpl(&bytes))
}

/// CUE / FPL 的时间格式是 mm:ss:ff，其中 ff 是 1/75 秒的 CD 扇区帧。
/// 转换为浮点秒数。
pub fn cue_time(s: &str) -> Option<f64> {
    let mut it = s.trim().split(':');
    let mm: f64 = it.next()?.trim().parse().ok()?;
    let ss: f64 = it.next()?.trim().parse().ok()?;
    let ff: f64 = it.next().unwrap_or("0").trim().parse().ok()?;
    Some(mm * 60.0 + ss + ff / 75.0)
}

// ------------------------------------------------------------------ CUE 解析与文本探测

/// 解码 CUE 文本（逐层探测 UTF-8 BOM, UTF-16LE BOM, UTF-8, Windows CP936/GBK）
pub fn decode_text(bytes: &[u8]) -> String {
    if bytes.starts_with(&[0xEF, 0xBB, 0xBF]) {
        return String::from_utf8_lossy(&bytes[3..]).into_owned();
    }
    if bytes.starts_with(&[0xFF, 0xFE]) {
        let units: Vec<u16> = bytes[2..]
            .chunks(2)
            .filter(|c| c.len() == 2)
            .map(|c| u16::from_le_bytes([c[0], c[1]]))
            .collect();
        return String::from_utf16_lossy(&units);
    }
    if let Ok(s) = std::str::from_utf8(bytes) {
        return s.to_owned();
    }
    #[cfg(windows)]
    if let Some(s) = gbk_decode(bytes) {
        return s;
    }
    String::from_utf8_lossy(bytes).into_owned()
}

#[cfg(windows)]
fn gbk_decode(bytes: &[u8]) -> Option<String> {
    #[link(name = "kernel32")]
    extern "system" {
        fn MultiByteToWideChar(
            code_page: u32,
            flags: u32,
            src: *const u8,
            src_len: i32,
            dst: *mut u16,
            dst_len: i32,
        ) -> i32;
    }
    unsafe {
        let n = MultiByteToWideChar(936, 0, bytes.as_ptr(), bytes.len() as i32, std::ptr::null_mut(), 0);
        if n <= 0 { return None; }
        let mut buf = vec![0u16; n as usize];
        let r = MultiByteToWideChar(936, 0, bytes.as_ptr(), bytes.len() as i32, buf.as_mut_ptr(), n);
        if r <= 0 { return None; }
        Some(String::from_utf16_lossy(&buf))
    }
}

#[derive(Clone, Debug, Default)]
pub struct CueTrack {
    pub title: String,
    pub performer: String,
    pub number: usize,
    pub start: f64,
    pub file: String,
}

#[derive(Clone, Debug, Default)]
pub struct CueDoc {
    pub album: String,
    pub performer: String,
    pub year: Option<String>,
    pub genre: Option<String>,
    pub tracks: Vec<CueTrack>,
}

fn unquote(s: &str) -> String {
    let t = s.trim();
    if let (Some(a), Some(b)) = (t.find('"'), t.rfind('"')) {
        if b > a { return t[a + 1..b].trim().to_owned(); }
    }
    t.split_whitespace().next().unwrap_or("").to_owned()
}

pub fn parse_cue(bytes: &[u8]) -> CueDoc {
    let text = decode_text(bytes);
    let mut doc = CueDoc::default();
    let mut file = String::new();
    let mut cur: Option<CueTrack> = None;

    for raw in text.lines() {
        let trimmed = raw.trim();
        let mut it = trimmed.splitn(2, |c: char| c.is_whitespace());
        let cmd = it.next().unwrap_or("").to_ascii_uppercase();
        let rest = it.next().unwrap_or("").trim();

        if cmd.is_empty() { continue; }
        if cmd == "REM" {
            let mut rem_it = rest.splitn(2, |c: char| c.is_whitespace());
            let sub = rem_it.next().unwrap_or("").to_ascii_uppercase();
            let val = rem_it.next().unwrap_or("").trim();
            match sub.as_str() {
                "DATE" | "YEAR" => if doc.year.is_none() { doc.year = Some(unquote(val)); },
                "GENRE" => if doc.genre.is_none() { doc.genre = Some(unquote(val)); },
                _ => {}
            }
            continue;
        }
        match cmd.as_str() {
            "TITLE" => match cur.as_mut() {
                Some(t) => t.title = unquote(rest),
                None => doc.album = unquote(rest),
            },
            "PERFORMER" => match cur.as_mut() {
                Some(t) => t.performer = unquote(rest),
                None => doc.performer = unquote(rest),
            },
            "FILE" => {
                if let Some(t) = cur.take() { doc.tracks.push(t); }
                file = unquote(rest);
            }
            "TRACK" => {
                if let Some(t) = cur.take() { doc.tracks.push(t); }
                let number = rest.split_whitespace().next()
                    .and_then(|n| n.parse::<usize>().ok()).unwrap_or(0);
                cur = Some(CueTrack { file: file.clone(), number, ..Default::default() });
            }
            "INDEX" => {
                let mut it_idx = rest.split_whitespace();
                let no = it_idx.next().unwrap_or("");
                let at = it_idx.next().and_then(cue_time);
                if let Some(t) = cur.as_mut() {
                    if no == "01" {
                        if let Some(v) = at { t.start = v; }
                    }
                }
            }
            _ => {}
        }
    }
    if let Some(t) = cur.take() { doc.tracks.push(t); }
    doc
}

// ------------------------------------------------------------------ 整轨 CD 发现与切片索引展开

#[derive(Clone, Debug)]
pub struct CdSubtrack {
    pub title: String,
    pub artist: String,
    pub album: String,
    pub track_number: usize,
    pub start: f64,
    pub end: Option<f64>,
    pub subtrack_path: String,
    pub audio_file: PathBuf,
}

impl CdSubtrack {
    pub fn duration(&self) -> f64 {
        self.end.map(|e| (e - self.start).max(0.0)).unwrap_or(0.0)
    }
}

#[derive(Clone, Debug)]
pub struct CdDisc {
    pub album_title: String,
    pub artist: String,
    pub year: Option<String>,
    pub genre: Option<String>,
    pub dir: PathBuf,
    pub audio_file: PathBuf,
    pub cover: Option<PathBuf>,
    pub tracks: Vec<CdSubtrack>,
}

const AUDIO_EXTS: &[&str] = &[
    "flac", "wav", "mp3", "m4a", "aac", "ogg", "opus", "dsf", "dff", "ape", "aiff", "aif"
];

fn is_audio_file(p: &Path) -> bool {
    p.extension()
        .and_then(|e| e.to_str())
        .map(|e| AUDIO_EXTS.contains(&e.to_ascii_lowercase().as_str()))
        .unwrap_or(false)
}

fn find_file_with_ext(dir: &Path, ext: &str) -> Option<PathBuf> {
    let entries = fs::read_dir(dir).ok()?;
    for entry in entries.flatten() {
        let p = entry.path();
        if p.is_file() {
            if let Some(e) = p.extension().and_then(|s| s.to_str()) {
                if e.eq_ignore_ascii_case(ext) {
                    return Some(p);
                }
            }
        }
    }
    None
}

/// 优先选择中文“封面”/cover/front 命名的图片
pub fn pick_cover(dir: &Path) -> Option<PathBuf> {
    let entries = fs::read_dir(dir).ok()?;
    let mut best: Option<(i32, PathBuf)> = None;
    for entry in entries.flatten() {
        let p = entry.path();
        if !p.is_file() { continue; }
        let ext = p.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
        if !["jpg", "jpeg", "png", "webp"].contains(&ext.as_str()) { continue; }
        let name = p.file_name().map(|n| n.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
        let score = if ["封面", "front", "cover", "folder", "albumart"].iter().any(|k| name.contains(k)) {
            100
        } else if ["封底", "back"].iter().any(|k| name.contains(k)) {
            10
        } else {
            30
        };
        if best.as_ref().map(|(s, _)| score > *s).unwrap_or(true) {
            best = Some((score, p));
        }
    }
    best.map(|(_, p)| p)
}

/// 探测一个目录是否为包含 .fpl 或 .cue 的整轨 CD 唱片目录。
/// 如果是，自动展开为所有的逻辑分轨 `CdSubtrack`。
pub fn discover_cd(dir: &Path) -> Option<CdDisc> {
    let fpl_path = find_file_with_ext(dir, "fpl");
    let cue_path = find_file_with_ext(dir, "cue");
    if fpl_path.is_none() && cue_path.is_none() {
        return None;
    }

    // 找到当前目录下的主音频物理文件（如 disc.flac, album.wav 等）
    let audio_candidates: Vec<PathBuf> = fs::read_dir(dir).ok()?
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_file() && is_audio_file(p))
        .collect();

    if audio_candidates.is_empty() {
        return None;
    }

    let fpl = fpl_path.and_then(|p| fs::read(p).ok()).map(|b| parse_fpl(&b)).filter(|v| !v.is_empty());
    let cue = cue_path.and_then(|p| fs::read(p).ok()).map(|b| parse_cue(&b)).filter(|c| !c.tracks.is_empty());

    let mut tracks: Vec<CdSubtrack> = Vec::new();
    let mut album_title = String::new();
    let mut album_artist = String::new();
    let mut year = None;
    let mut genre = None;

    // 优先根据 CUE / FPL 引用的音频文件名匹配，找不到则回退到当前目录第一个音频文件
    let primary_audio = if let Some(ct) = cue.as_ref().and_then(|c| c.tracks.first()) {
        let cand = dir.join(&ct.file);
        if cand.is_file() { cand } else { audio_candidates[0].clone() }
    } else if let Some(ref_file) = fpl.as_ref().and_then(|f| f.first()).and_then(|t| t.referenced_file()) {
        let cand = dir.join(ref_file);
        if cand.is_file() { cand } else { audio_candidates[0].clone() }
    } else {
        audio_candidates[0].clone()
    };

    if let Some(doc) = &cue {
        album_title = doc.album.clone();
        album_artist = doc.performer.clone();
        year = doc.year.clone();
        genre = doc.genre.clone();
        for (i, ct) in doc.tracks.iter().enumerate() {
            let title = ct.title.clone();
            let artist = if ct.performer.is_empty() { album_artist.clone() } else { ct.performer.clone() };
            let track_number = if ct.number > 0 { ct.number } else { i + 1 };
            tracks.push(CdSubtrack {
                title,
                artist,
                album: album_title.clone(),
                track_number,
                start: ct.start,
                end: None,
                subtrack_path: String::new(),
                audio_file: primary_audio.clone(),
            });
        }
        // 若同时有 FPL，用 FPL 补全中文标签
        if let Some(fpl_tracks) = &fpl {
            if album_title.is_empty() {
                album_title = fpl_tracks.first().map(|t| t.album().to_string()).unwrap_or_default();
            }
            if album_artist.is_empty() {
                album_artist = fpl_tracks.first().map(|t| t.artist().to_string()).unwrap_or_default();
            }
            if year.is_none() {
                year = fpl_tracks.first().and_then(|t| {
                    let y = t.get("date");
                    if y.is_empty() { None } else { Some(y.to_string()) }
                });
            }
            if genre.is_none() {
                genre = fpl_tracks.first().and_then(|t| {
                    let g = t.get("genre");
                    if g.is_empty() { None } else { Some(g.to_string()) }
                });
            }
            for (i, ft) in fpl_tracks.iter().enumerate() {
                if let Some(t) = tracks.get_mut(i) {
                    if t.title.is_empty() { t.title = ft.title().to_string(); }
                    if t.artist.is_empty() { t.artist = ft.artist().to_string(); }
                    if t.album.is_empty() { t.album = ft.album().to_string(); }
                }
            }
        }
    } else if let Some(fpl_tracks) = &fpl {
        album_title = fpl_tracks.first().map(|t| t.album().to_string()).unwrap_or_default();
        album_artist = fpl_tracks.first().map(|t| t.artist().to_string()).unwrap_or_default();
        year = fpl_tracks.first().and_then(|t| {
            let y = t.get("date");
            if y.is_empty() { None } else { Some(y.to_string()) }
        });
        genre = fpl_tracks.first().and_then(|t| {
            let g = t.get("genre");
            if g.is_empty() { None } else { Some(g.to_string()) }
        });
        for (i, ft) in fpl_tracks.iter().enumerate() {
            tracks.push(CdSubtrack {
                title: ft.title().to_string(),
                artist: ft.artist().to_string(),
                album: album_title.clone(),
                track_number: ft.tracknumber().unwrap_or(i + 1),
                start: ft.start_seconds(),
                end: None,
                subtrack_path: String::new(),
                audio_file: primary_audio.clone(),
            });
        }
    }

    if tracks.is_empty() {
        return None;
    }

    if album_title.is_empty() {
        album_title = dir.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "CD Album".into());
    }

    // 按起点排序算出每首终点区间 [start, end)
    tracks.sort_by(|a, b| a.start.partial_cmp(&b.start).unwrap_or(std::cmp::Ordering::Equal));
    for i in 0..tracks.len() {
        if i + 1 < tracks.len() {
            tracks[i].end = Some(tracks[i + 1].start);
        } else {
            // 最后一首：若有 FPL 时长，推算最后一首的 end
            if let Some(fpl_tracks) = &fpl {
                if let Some(ft) = fpl_tracks.get(i) {
                    if let Some(dur) = ft.duration {
                        if dur > 0.0 {
                            tracks[i].end = Some(tracks[i].start + dur);
                        }
                    }
                }
            }
        }
        tracks[i].album = album_title.clone();
        tracks[i].subtrack_path = build_subtrack_path(&tracks[i].audio_file, tracks[i].track_number, tracks[i].start, tracks[i].end);
    }

    Some(CdDisc {
        album_title,
        artist: album_artist,
        year,
        genre,
        dir: dir.to_path_buf(),
        audio_file: primary_audio,
        cover: pick_cover(dir),
        tracks,
    })
}

/// 把常规音频文件列表中的整轨 CD（含有 .cue 或 .fpl）自动展开为分轨子路径。
/// 例如：E:\2000.周杰伦.JAY\周杰伦.JAY.flac 会被展开为 10 条 #track=1...#track=10 的子音轨路径。
pub fn expand_cd_tracks(files: Vec<PathBuf>) -> Vec<PathBuf> {
    let mut dirs = std::collections::HashSet::new();
    for f in &files {
        if let Some(parent) = f.parent() {
            dirs.insert(parent.to_path_buf());
        }
    }

    let mut cd_discs = Vec::new();
    for d in &dirs {
        if let Some(cd) = discover_cd(d) {
            cd_discs.push(cd);
        }
    }

    if cd_discs.is_empty() {
        return files;
    }

    let mut result = Vec::with_capacity(files.len() + 16);
    for f in files {
        let matched_cd = cd_discs.iter().find(|cd| {
            cd.audio_file == f || cd.audio_file.canonicalize().ok() == f.canonicalize().ok()
        });

        if let Some(cd) = matched_cd {
            log::info!("💿 识别并展开整轨 CD 唱片: 《{}》({} 首分轨) -> {:?}", cd.album_title, cd.tracks.len(), cd.audio_file);
            for t in &cd.tracks {
                result.push(PathBuf::from(&t.subtrack_path));
            }
        } else {
            result.push(f);
        }
    }

    result
}

#[cfg(test)]
mod tests {
    use super::*;

    fn build_mock_fpl(file_url: &str, title: &str, artist: &str, ref_file: &str, offset: &str) -> Vec<u8> {
        let off = |s: &str, d: &mut Vec<u8>| -> u32 {
            let o = d.len() as u32;
            d.extend_from_slice(s.as_bytes());
            d.push(0);
            o
        };

        let mut data: Vec<u8> = Vec::new();
        let o_title = off("title", &mut data);
        let o_artist = off("artist", &mut data);
        let o_title_v = off(title, &mut data);
        let o_artist_v = off(artist, &mut data);
        let o_ref = off("referenced_file", &mut data);
        let o_ref_v = off(ref_file, &mut data);
        let o_off = off("referenced_offset", &mut data);
        let o_off_v = off(offset, &mut data);
        let o_file = off(file_url, &mut data);

        let primary = 2usize;
        let second = 2usize;
        let sec_off = 1 + 3 * primary;
        let real = sec_off + second * 2;
        let kr: Vec<u32> = vec![
            0, o_title,
            1, o_artist,
            0,
            o_title_v, o_artist_v,
            o_ref, o_ref_v,
            o_off, o_off_v,
        ];

        let mut chunk = [0u8; 68];
        chunk[4..8].copy_from_slice(&o_file.to_le_bytes());
        chunk[28..36].copy_from_slice(&245.5f64.to_le_bytes());
        chunk[52..56].copy_from_slice(&((real + 3) as u32).to_le_bytes());
        chunk[56..60].copy_from_slice(&(primary as u32).to_le_bytes());
        chunk[60..64].copy_from_slice(&(second as u32).to_le_bytes());
        chunk[64..68].copy_from_slice(&(sec_off as u32).to_le_bytes());

        let mut b = vec![0u8; 16];
        b.extend_from_slice(&(data.len() as u32).to_le_bytes());
        b.extend_from_slice(&data);
        b.extend_from_slice(&1u32.to_le_bytes());
        b.extend_from_slice(&chunk);
        for k in kr {
            b.extend_from_slice(&k.to_le_bytes());
        }
        b
    }

    #[test]
    fn test_subtrack_uri_roundtrip() {
        let path = Path::new("C:/Music/album.flac");
        let uri = build_subtrack_path(path, 2, 239.026, Some(450.000));
        assert!(uri.contains("#track=2&start=239.026&end=450.000"));

        let (base, info) = parse_subtrack_path(&uri);
        assert_eq!(base, PathBuf::from("C:/Music/album.flac"));
        let info = info.unwrap();
        assert_eq!(info.track_number, 2);
        assert!((info.start_seconds - 239.026).abs() < 1e-4);
        assert_eq!(info.end_seconds, Some(450.0));
        assert!((info.duration().unwrap() - 210.974).abs() < 1e-4);
    }

    #[test]
    fn test_cue_parsing() {
        let cue = b"TITLE \"JAY\"\nPERFORMER \"Jay Chou\"\nFILE \"disc.flac\" WAVE\n  TRACK 01 AUDIO\n    TITLE \"Song 1\"\n    INDEX 01 00:00:00\n  TRACK 02 AUDIO\n    TITLE \"Song 2\"\n    INDEX 01 03:59:02\n";
        let doc = parse_cue(cue);
        assert_eq!(doc.album, "JAY");
        assert_eq!(doc.performer, "Jay Chou");
        assert_eq!(doc.tracks.len(), 2);
        assert_eq!(doc.tracks[1].title, "Song 2");
        assert!((doc.tracks[1].start - 239.0266667).abs() < 1e-4);
    }

    #[test]
    fn test_parse_fpl_binary() {
        let bin = build_mock_fpl(
            "file://album.cue",
            "Track 01",
            "Test Artist",
            "album.flac",
            "03:59:02",
        );
        let tracks = parse_fpl(&bin);
        assert_eq!(tracks.len(), 1);
        let t = &tracks[0];
        assert_eq!(t.file, "album.cue");
        assert_eq!(t.duration, Some(245.5));
        assert_eq!(t.title(), "Track 01");
        assert_eq!(t.artist(), "Test Artist");
        assert!((t.start_seconds() - 239.0266667).abs() < 1e-6);
    }

    #[test]
    fn test_discover_jay() {
        let dir = Path::new(r"E:\2000.周杰伦.JAY");
        if !dir.exists() { return; }
        let cd = discover_cd(dir).expect("Failed to discover CD on E:\\2000.周杰伦.JAY");
        assert_eq!(cd.album_title, "JAY");
        assert_eq!(cd.artist, "周杰伦");
        assert_eq!(cd.tracks.len(), 10);
        assert_eq!(cd.tracks[0].title, "可愛女人");
        assert_eq!(cd.tracks[9].title, "反方向的鐘");
        assert!(cd.tracks[0].duration() > 200.0);
        assert!(cd.tracks[9].duration() > 200.0);

        let files = vec![dir.join("周杰伦.JAY.flac")];
        let expanded = expand_cd_tracks(files);
        assert_eq!(expanded.len(), 10);
        assert!(expanded[0].to_string_lossy().contains("#track=1&start=0.000"));
        assert!(expanded[9].to_string_lossy().contains("#track=10&start="));
    }
}
