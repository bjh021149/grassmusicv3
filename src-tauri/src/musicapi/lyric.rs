//! Lyric parsing ported from grassMusicV2 (Flutter).
//!
//! Source of truth:
//!   - lib/extensions/remove_metadata_extention.dart  (`parsedLyrics`)
//!   - lib/extensions/yrc_process.dart                 (`convertYrcToNewFormat` / `convertYrcLines`)
//!   - lib/widgets/lrc/lrc_lyrics_plugin.dart          (`_parseLrc`, multi time-tag)
//!   - lib/widgets/lrc/lyrics_plugin.dart              (`^\[(\d+),(\d+)\](.*)`, char regex)
//!   - lib/models/netease_music.dart                   (LyricLine / LyricWord / RawLyricResponse)
//!
//! All timestamps are milliseconds (Dart `Duration.inMilliseconds` equivalent).

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashMap;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct LyricWord {
    /// Start time of this word, in ms (absolute within the song).
    pub start_ms: u64,
    pub duration_ms: u64,
    pub word: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct LyricLine {
    pub start_ms: u64,
    /// End time = next line's start; last line falls back to song duration.
    pub end_ms: u64,
    pub text: String,
    /// Only populated when parsing YRC (word-by-word) lyrics.
    #[serde(skip_serializing_if = "Vec::is_empty", default)]
    pub words: Vec<LyricWord>,
    /// Translated text aligned onto this line (`tlyric`), already merged by time.
    /// Frontend renders it as a dim sub-line; absent when the song has no translation.
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub translation: Option<String>,
}

#[derive(Debug, Clone, Serialize, Default)]
pub struct LyricTrack {
    pub raw: String,
    pub lines: Vec<LyricLine>,
    pub has_content: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct ParsedLyric {
    pub sgc: bool,
    pub sfy: bool,
    pub qfy: bool,
    /// Normal LRC timeline.
    pub lrc: LyricTrack,
    /// Translated lyric (same `[mm:ss.xx]` format).
    pub tlyric: LyricTrack,
    /// Karaoke lyric (WAP format; kept raw, not parsed into lines).
    pub klyric: LyricTrack,
    /// Word-by-word lyric (YRC `[start,duration]字(start,duration)` format).
    pub yrc: LyricTrack,
    /// Romaji lyric (same LRC format).
    pub romalrc: LyricTrack,
    /// Metadata lines extracted from `{...}` blocks (e.g. title/offset).
    pub meta: String,
}

/// Split metadata (`{...}` lines) from lyric content.
/// Mirrors `LyricsParser.parsedLyrics()`:
///   - a line whose trimmed form starts with `{` and ends with `}` goes to meta
///   - other non-empty lines have inline `{...}` removed and go to lyrics
pub fn strip_metadata(input: &str) -> (String, String) {
    let mut meta = Vec::new();
    let mut lyrics = Vec::new();

    for line in input.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with('{') && trimmed.ends_with('}') {
            meta.push(line.to_string());
        } else if !trimmed.is_empty() {
            lyrics.push(remove_inline_braces(line));
        }
    }
    (meta.join("\n"), lyrics.join("\n"))
}

/// Remove inline `{...}` segments from a line (Dart `RegExp(r'\{[^}]*\}')`).
fn remove_inline_braces(line: &str) -> String {
    let bytes = line.as_bytes();
    let mut out = String::with_capacity(line.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'{' {
            // Skip through the matching '}' (or end of line if unterminated).
            while i < bytes.len() && bytes[i] != b'}' {
                i += 1;
            }
            if i < bytes.len() {
                i += 1;
            }
        } else {
            // Push the whole UTF-8 char, not just one byte.
            let ch = line[i..].chars().next().unwrap();
            out.push(ch);
            i += ch.len_utf8();
        }
    }
    out
}

/// Parse a standard LRC text into ordered lines with end times.
/// Mirrors `LrcLyricsWidget._parseLrc()`:
///   - regex `\[(\d+):(\d+)\.(\d+)\]` (all matches per line)
///   - text = substring after LAST time tag
///   - one LyricLine per time tag
///   - sort by time; end = next line's start (last = song duration)
pub fn parse_lrc(input: &str, duration_ms: u64) -> Vec<LyricLine> {
    let (_, content) = strip_metadata(input);
    let mut lines: Vec<LyricLine> = Vec::new();

    for raw_line in content.lines() {
        let tags = parse_lrc_tags(raw_line);
        if tags.is_empty() {
            continue;
        }
        // Text after the last time tag (Dart: `line.substring(timeTags.last.end)`).
        let last_end = last_tag_end(raw_line).unwrap_or(0);
        let text = raw_line.get(last_end..).unwrap_or("").trim().to_string();
        if text.is_empty() {
            continue;
        }
        for start_ms in tags {
            lines.push(LyricLine {
                start_ms,
                end_ms: 0,
                text: text.clone(),
                words: Vec::new(),
                translation: None,
            });
        }
    }

    lines.sort_by_key(|l| l.start_ms);
    fill_end_times(&mut lines, duration_ms);
    lines
}

/// Extract every `[mm:ss.xx]` tag from a line, returning their ms values.
fn parse_lrc_tags(line: &str) -> Vec<u64> {
    let bytes = line.as_bytes();
    let mut result = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'[' {
            if let Some((ms, end)) = parse_bracket_time(&line[i..]) {
                result.push(ms);
                i += end;
                continue;
            }
        }
        i += 1;
    }
    result
}

/// Parse `[digits:digits.digits]` at the start of `s`.
/// Returns (ms, consumed_byte_len).
fn parse_bracket_time(s: &str) -> Option<(u64, usize)> {
    let b = s.as_bytes();
    if b.first() != Some(&b'[') {
        return None;
    }
    let mut i = 1;
    let digits = |start: usize, b: &[u8]| -> Option<(u64, usize)> {
        let mut j = start;
        let mut v = 0u64;
        while j < b.len() && b[j].is_ascii_digit() {
            v = v.saturating_mul(10).saturating_add((b[j] - b'0') as u64);
            j += 1;
        }
        if j == start { None } else { Some((v, j)) }
    };
    let (min, p) = digits(i, b)?;
    if p >= b.len() || b[p] != b':' { return None; }
    i = p + 1;
    let (sec, p) = digits(i, b)?;
    if p >= b.len() || b[p] != b'.' { return None; }
    i = p + 1;
    let (frac, p) = digits(i, b)?;
    if p >= b.len() || b[p] != b']' { return None; }
    Some((min.saturating_mul(60_000)
        .saturating_add(sec.saturating_mul(1000))
        .saturating_add(frac_to_ms(frac, p - i)), p + 1))
}

/// LRC 的小数部分是「秒的小数位」，不是毫秒字面量：
/// `.5` → 500ms、`.50` → 500ms、`.500` → 500ms。
///
/// 早期按 Dart `int.parse(group(3))` 直接当毫秒（`.50` → 50ms），会让整首歌词
/// 提前最多 900ms，也和前端 `lrcParser.ts` 的换算不一致；翻译行要贴到
/// 毫秒精确的 yrc 行上，误差必须消掉，所以这里按标准换算是唯一正确的做法。
fn frac_to_ms(frac: u64, digits_len: usize) -> u64 {
    match digits_len {
        0 => 0,
        1 => frac.saturating_mul(100),
        2 => frac.saturating_mul(10),
        3 => frac,
        // `.1234` 这类超长小数：只取前三位（高三位才是毫秒量级）。
        n => frac / 10u64.saturating_pow((n - 3) as u32),
    }
}

fn last_tag_end(line: &str) -> Option<usize> {
    let bytes = line.as_bytes();
    let mut last = None;
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'[' {
            if let Some((_, end)) = parse_bracket_time(&line[i..]) {
                last = Some(i + end);
                i += end;
                continue;
            }
        }
        i += 1;
    }
    last
}

fn fill_end_times(lines: &mut [LyricLine], duration_ms: u64) {
    let n = lines.len();
    for i in 0..n {
        lines[i].end_ms = if i < n - 1 { lines[i + 1].start_ms } else { duration_ms };
    }
}

/// Convert one YRC line from Netease raw format into the format Flutter expects.
///
/// Mirrors `YrcLyricConverter.convertYrcToNewFormat()`:
///   - metadata line starting with `{` is kept unchanged
///   - line tag `[start,duration]` kept
///   - char `(start,duration,xxx)char` -> `char(start,duration)`
///   - char `)char` with no timing -> bare `char`
pub fn convert_yrc_line(line: &str) -> String {
    if line.trim_start().starts_with('{') {
        return line.to_string();
    }
    let header = match parse_yrc_header(line) {
        Some(h) => h,
        None => return line.to_string(),
    };
    let content = &line[header.1..];
    let mut out = format!("[{},{}]", header.0 .0, header.0 .1);
    let chars: Vec<(usize, usize)> = yrc_char_spans(content);
    let mut last = 0;
    for (start, end) in chars {
        if start > last {
            out.push_str(&content[last..start]);
        }
        let token = &content[start..end];
        // `(s,d,x)word` -> `word(s,d)`; `)word` -> `word`
        if let Some(converted) = convert_char_token(token) {
            out.push_str(&converted);
        } else {
            out.push_str(token);
        }
        last = end;
    }
    if last < content.len() {
        out.push_str(&content[last..]);
    }
    out
}

/// Returns ((start_ms, duration_ms), content_byte_offset).
fn parse_yrc_header(line: &str) -> Option<((u64, u64), usize)> {
    let b = line.as_bytes();
    if b.first() != Some(&b'[') { return None; }
    let mut i = 1;
    let num = |b: &[u8], i: &mut usize| -> Option<u64> {
        let s = *i;
        let mut v = 0u64;
        while *i < b.len() && b[*i].is_ascii_digit() {
            v = v.saturating_mul(10).saturating_add((b[*i] - b'0') as u64);
            *i += 1;
        }
        if *i == s { None } else { Some(v) }
    };
    let start = num(b, &mut i)?;
    if i >= b.len() || b[i] != b',' { return None; }
    i += 1;
    let dur = num(b, &mut i)?;
    if i >= b.len() || b[i] != b']' { return None; }
    i += 1;
    Some(((start, dur), i))
}

/// Find spans matching Dart regex
/// `\((\d+),(\d+),\d+\)([^()\s]+)|\)([^()\s]+)`.
/// Returns byte ranges of the full match within `content`.
fn yrc_char_spans(content: &str) -> Vec<(usize, usize)> {
    let b = content.as_bytes();
    let mut spans = Vec::new();
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'(' {
            // Try `(d,d,d)word`
            let mut j = i + 1;
            let mut commas = 0;
            while j < b.len() {
                if b[j].is_ascii_digit() { j += 1; }
                else if b[j] == b',' { commas += 1; j += 1; }
                else { break; }
            }
            if commas == 2 && j < b.len() && b[j] == b')' {
                let word_start = j + 1;
                let mut k = word_start;
                while k < b.len() && !matches!(b[k], b'(' | b')') && !b[k].is_ascii_whitespace() {
                    k += 1;
                }
                if k > word_start {
                    spans.push((i, k));
                    i = k;
                    continue;
                }
            }
        } else if b[i] == b')' {
            // `)word` no timing
            let word_start = i + 1;
            let mut k = word_start;
            while k < b.len() && !matches!(b[k], b'(' | b')') && !b[k].is_ascii_whitespace() {
                k += 1;
            }
            if k > word_start {
                spans.push((i, k));
                i = k;
                continue;
            }
        }
        i += 1;
    }
    spans
}

fn convert_char_token(token: &str) -> Option<String> {
    let b = token.as_bytes();
    if b.first() == Some(&b'(') {
        let close = token.find(')')?;
        let params = &token[1..close];
        let parts: Vec<&str> = params.split(',').collect();
        if parts.len() == 3 && parts.iter().all(|p| !p.is_empty() && p.bytes().all(|c| c.is_ascii_digit())) {
            let word = &token[close + 1..];
            return Some(format!("{}({},{})", word, parts[0], parts[1]));
        }
    } else if b.first() == Some(&b')') {
        return Some(token[1..].to_string());
    }
    None
}

/// Parse YRC lyrics into lines with word-level timing.
/// Mirrors `lyrics_plugin.dart`: line `^\[(\d+),(\d+)\](.*)`,
/// word `([^\s\(]+)\((\d+),(\d+)\)`.
pub fn parse_yrc(input: &str, duration_ms: u64) -> Vec<LyricLine> {
    let (_, content) = strip_metadata(input);
    let mut lines: Vec<LyricLine> = Vec::new();

    for raw in content.lines() {
        let converted = convert_yrc_line(raw);
        let Some(((start, dur), off)) = parse_yrc_header(&converted) else { continue };
        let body = &converted[off..];
        let mut words: Vec<LyricWord> = Vec::new();
        // Flutter regex `([^\s\(]+)\((\d+),(\d+)\)`: a word is the run of
        // non-space/non-'(' chars immediately before a `(start,duration)` group.
        let mut pending = String::new();
        let mut i = 0usize;
        let b = body.as_bytes();
        while i < b.len() {
            if b[i] == b'(' {
                if let Some((ws, wd, end)) = parse_word_timing(&body[i..]) {
                    // 空格保留为**词的前导空格**：转换后的格式是 `词(start,dur) 词(start,dur)`，
                    // 英文 yrc 的每个词是独立 token，吞掉空格会显示成 `It'salwayslikethis`。
                    // 首词去掉前导空格，避免行首多一个空格。
                    let raw_word = if words.is_empty() { pending.trim_start() } else { pending.as_str() };
                    let word = raw_word.trim_end();
                    if !word.is_empty() {
                        words.push(LyricWord { start_ms: ws, duration_ms: wd, word: word.to_string() });
                    }
                    pending.clear();
                    i += end;
                    continue;
                }
            }
            let ch = body[i..].chars().next().unwrap();
            pending.push(ch);
            i += ch.len_utf8();
        }
        // Any trailing run without a timing group uses the line's own time.
        let trailing = pending.trim();
        if !trailing.is_empty() {
            words.push(LyricWord { start_ms: start, duration_ms: dur, word: trailing.to_string() });
        }
        let line_text: String = words.iter().map(|w| w.word.as_str()).collect::<String>();
        if line_text.is_empty() { continue; }
        lines.push(LyricLine {
            start_ms: start,
            end_ms: 0,
            text: line_text,
            words,
            translation: None,
        });
    }

    lines.sort_by_key(|l| l.start_ms);
    fill_end_times(&mut lines, duration_ms);
    lines
}

/// Parse `(start,duration)` at the start of `s`; returns (start, duration, consumed).
fn parse_word_timing(s: &str) -> Option<(u64, u64, usize)> {
    let b = s.as_bytes();
    if b.first() != Some(&b'(') { return None; }
    let close = s.find(')')?;
    let parts: Vec<&str> = s[1..close].split(',').collect();
    if parts.len() != 2 { return None; }
    let start = parts[0].parse::<u64>().ok()?;
    let dur = parts[1].parse::<u64>().ok()?;
    Some((start, dur, close + 1))
}

/// 贴翻译（`tlyric`）到主行上。
///
/// 实测关键事实（id=1352475）：`tlyric` 的时间戳与 **`lrc`** 严格一致，
/// 而 **`yrc` 是另一套时间**（同一句歌词整体偏 0.2~0.9s，行数还更少）。
/// 所以不能拿「时间就近」去贴 yrc —— 会大面积贴错行或全部丢掉。分两步：
///
/// 1. 译文 → `lrc` 行：同一份歌词的两条轨，唯一可靠的对齐键就是时间戳。
/// 2. `lrc` 的译文 → `yrc` 行：先按**文本**匹配（同一句歌词文本相同，
///    归一化掉空白与标点后比较），文本对不上才退回时间兜底（放宽到 1.5s）。
///
/// 显示用的是 yrc 行（逐字填充更准），译文却来自 lrc 的时间轴 —— 这一步
/// 就是把两条轴接通的地方。
pub fn attach_translations(lrc: &mut [LyricLine], yrc: &mut [LyricLine], translations: &[LyricLine]) {
    /// lrc ↔ tlyric：同一份歌词，时间严格一致，只留很小的容差。
    const SAME_TRACK_MS: u64 = 300;
    /// yrc ↔ lrc 的兜底：两套时间轴最大实测偏差约 0.9s。
    const CROSS_TRACK_MS: u64 = 1500;
    if translations.is_empty() {
        return;
    }

    // 1) 译文贴到 lrc 行。
    let lrc_times: Vec<u64> = lrc.iter().map(|l| l.start_ms).collect();
    for tr in translations {
        let text = tr.text.trim();
        if text.is_empty() {
            continue;
        }
        if let Some(i) = nearest_index(&lrc_times, tr.start_ms, SAME_TRACK_MS) {
            if lrc[i].translation.is_none() {
                lrc[i].translation = Some(text.to_string());
            }
        }
    }

    if yrc.is_empty() {
        return;
    }

    // 2) 把 lrc 上已贴好的译文搬到 yrc 行：先文本、后时间。
    let mut by_text: HashMap<String, Vec<(u64, String)>> = HashMap::new();
    let mut by_time: Vec<(u64, String)> = Vec::new();
    for line in lrc.iter() {
        if let Some(tr) = &line.translation {
            by_text
                .entry(norm_lyric_text(&line.text))
                .or_default()
                .push((line.start_ms, tr.clone()));
            by_time.push((line.start_ms, tr.clone()));
        }
    }
    if by_time.is_empty() {
        return;
    }

    for line in yrc.iter_mut() {
        let key = norm_lyric_text(&line.text);
        let hit = by_text
            .get(&key)
            .and_then(|cands| nearest_with_dist(cands, line.start_ms).map(|(_, t)| t))
            .or_else(|| {
                nearest_with_dist(&by_time, line.start_ms)
                    .filter(|(dist, _)| *dist <= CROSS_TRACK_MS)
                    .map(|(_, t)| t)
            });
        line.translation = hit.map(|t| t.to_string());
    }
}

/// 归一化文本，只留字母/数字（含 CJK），用于跨轨匹配。
///
/// `parse_yrc` 拼文本时丢掉空白（英文 yrc 的每个词是独立 token），
/// 而 lrc 保留空格和标点 —— 不归一化的话英文行一句都对不上。
fn norm_lyric_text(s: &str) -> String {
    s.chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(|c| c.to_lowercase())
        .collect()
}

fn nearest_index(times: &[u64], at: u64, tolerance: u64) -> Option<usize> {
    times
        .iter()
        .enumerate()
        .map(|(i, t)| (t.abs_diff(at), i))
        .min_by_key(|(d, _)| *d)
        .filter(|(d, _)| *d <= tolerance)
        .map(|(_, i)| i)
}

fn nearest_with_dist(items: &[(u64, String)], at: u64) -> Option<(u64, &str)> {
    items
        .iter()
        .map(|(t, s)| (t.abs_diff(at), s.as_str()))
        .min_by_key(|(d, _)| *d)
}

/// Parse the raw `/lyric/new` JSON response into structured, frontend-ready data.
/// `duration_ms` is the song length used to close the last line's end time.
pub fn parse_lyric_response(v: &Value, duration_ms: u64) -> ParsedLyric {
    let track_string = |key: &str| -> String {
        v.get(key)
            .and_then(|x| x.get("lyric"))
            .and_then(|x| x.as_str())
            .unwrap_or("")
            .to_string()
    };

    let lrc_raw = track_string("lrc");
    let tlyric_raw = track_string("tlyric");
    let klyric_raw = track_string("klyric");
    let yrc_raw = track_string("yrc");
    let romalrc_raw = track_string("romalrc");
    let (meta, _) = strip_metadata(&lrc_raw);

    let mk = |raw: &str, lines: Vec<LyricLine>| LyricTrack {
        has_content: !raw.is_empty(),
        raw: raw.to_string(),
        lines,
    };

    let tlyric_lines = parse_lrc(&tlyric_raw, duration_ms);
    let mut lrc_lines = parse_lrc(&lrc_raw, duration_ms);
    let mut yrc_lines = parse_yrc(&yrc_raw, duration_ms);
    // 译文先贴 lrc（同一条时间轴），再按文本搬到 yrc 行上。
    attach_translations(&mut lrc_lines, &mut yrc_lines, &tlyric_lines);

    ParsedLyric {
        sgc: v.get("sgc").and_then(|x| x.as_bool()).unwrap_or(false),
        sfy: v.get("sfy").and_then(|x| x.as_bool()).unwrap_or(false),
        qfy: v.get("qfy").and_then(|x| x.as_bool()).unwrap_or(false),
        lrc: mk(&lrc_raw, lrc_lines),
        tlyric: mk(&tlyric_raw, tlyric_lines),
        // klyric uses a different (WAP) timeline; expose raw + flag only.
        klyric: mk(&klyric_raw, Vec::new()),
        yrc: mk(&yrc_raw, yrc_lines),
        romalrc: mk(&romalrc_raw, parse_lrc(&romalrc_raw, duration_ms)),
        meta,
    }
}

/// Convenience for tests / callers that want a JSON object.
pub fn parse_lyric_response_json(v: &Value, duration_ms: u64) -> Value {
    serde_json::to_value(parse_lyric_response(v, duration_ms)).unwrap_or(json!({}))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strips_metadata_lines_and_inline_braces() {
        let input = "{\"t\":0,\"c\":[]}\n[00:01.00]hello {x}world\n[00:02.00]second";
        let (meta, lyrics) = strip_metadata(input);
        assert!(meta.contains("\"t\":0"));
        assert_eq!(lyrics, "[00:01.00]hello world\n[00:02.00]second");
    }

    #[test]
    fn parses_multi_time_tags_sorted_with_end_times() {
        let input = "[00:02.00]B\n[00:01.00]A\n[00:03.50][00:05.00]C";
        let lines = parse_lrc(input, 7_000);
        assert_eq!(lines.len(), 4);
        // NOTE: the fractional part is decimal seconds (LRC standard), like the
        // frontend `lrcParser.ts` — "[00:03.50]" = 3500ms.
        assert_eq!((lines[0].start_ms, lines[0].text.clone(), lines[0].end_ms), (1000, "A".into(), 2000));
        assert_eq!((lines[1].start_ms, lines[1].text.clone(), lines[1].end_ms), (2000, "B".into(), 3500));
        assert_eq!(lines[2].start_ms, 3500);
        assert_eq!(lines[3].start_ms, 5000);
        assert_eq!(lines[3].end_ms, 7000); // last line closes at duration
    }

    #[test]
    fn scales_fraction_by_digit_count() {
        let lines = parse_lrc("[00:01.5]a\n[00:02.50]b\n[00:03.500]c\n[00:04.2500]d", 9_000);
        assert_eq!(lines.iter().map(|l| l.start_ms).collect::<Vec<_>>(), vec![1500, 2500, 3500, 4250]);
    }

    #[test]
    fn parses_translation_track() {
        let input = "[00:20.80]\n[00:40.96]中速\n[00:41.51]小行板";
        let lines = parse_lrc(input, 60_000);
        assert_eq!(lines.len(), 2);
        assert_eq!(lines[0].text, "中速");
        // "[00:40.96]" → 40s + 960ms (.96 = 96 hundredths).
        assert_eq!(lines[0].start_ms, 40_960);
    }

    #[test]
    fn attaches_translation_to_lrc_then_yrc_by_text() {
        // 真实形态（id=1352475）：tlyric 与 lrc 同时间，yrc 整体偏 900ms 且行数更少。
        let lrc_raw = "[00:33.19]It's always like this,people I know\n[00:36.42]Read many books and save every dream";
        let tr_raw = "[00:33.19]总是如此 我认识的人们\n[00:36.42]饱读诗书 珍藏每个梦境";
        let yrc_raw = "[32290,4000](32290,300,0)It's (32590,300,0)always (32890,300,0)like (33190,200,0)this, (33390,200,0)people (33590,300,0)I (33890,300,0)know\n[36640,4000](36640,300,0)Read (36940,300,0)many (37240,300,0)books (37540,300,0)and (37840,300,0)save (38140,300,0)every (38440,300,0)dream";
        let mut lrc = parse_lrc(lrc_raw, 60_000);
        let mut yrc = parse_yrc(yrc_raw, 60_000);
        let tr = parse_lrc(tr_raw, 60_000);

        attach_translations(&mut lrc, &mut yrc, &tr);

        assert_eq!(lrc[0].translation.as_deref(), Some("总是如此 我认识的人们"));
        assert_eq!(lrc[1].translation.as_deref(), Some("饱读诗书 珍藏每个梦境"));
        // 文本能对上（空白差异被归一化掉），即使 yrc 时间偏了 900ms 也贴对。
        assert_eq!(yrc[0].translation.as_deref(), Some("总是如此 我认识的人们"));
        assert_eq!(yrc[1].translation.as_deref(), Some("饱读诗书 珍藏每个梦境"));
        // 逐字数据不受影响，且英文词间空格保留（此前会被吞掉）。
        assert_eq!(yrc[0].text, "It's always like this, people I know");
        assert_eq!(yrc[0].words[0].word, "It's");
        assert_eq!(yrc[0].words[1].word, " always");
    }

    #[test]
    fn skips_translation_that_is_too_far() {
        let mut lrc = parse_lrc("[00:01.00]a\n[00:05.00]b", 6_000);
        let mut yrc: Vec<LyricLine> = Vec::new();
        let tr = parse_lrc("[00:03.00]远", 6_000);
        attach_translations(&mut lrc, &mut yrc, &tr);
        assert!(lrc.iter().all(|l| l.translation.is_none()));
    }

    #[test]
    fn converts_yrc_char_format() {
        // Netease raw YRC: `(start,duration,flag)char`; Flutter converts to `char(start,duration)`.
        let raw = "[0,1000](0,200,0)字(200,300,0)词";
        let converted = convert_yrc_line(raw);
        assert_eq!(converted, "[0,1000]字(0,200)词(200,300)");
    }

    #[test]
    fn parses_yrc_words() {
        let raw = "[0,1000](0,200,0)字(200,300,0)词\n[1000,900](1000,400,0)你(1400,500,0)好";
        let lines = parse_yrc(raw, 3000);
        assert_eq!(lines.len(), 2);
        assert_eq!(lines[0].text, "字词");
        assert_eq!(lines[0].words.len(), 2);
        assert_eq!(lines[0].words[0].start_ms, 0);
        assert_eq!(lines[0].words[1].start_ms, 200);
        assert_eq!(lines[1].words[0].word, "你");
        assert_eq!(lines[1].end_ms, 3000);
    }

    #[test]
    fn parses_full_response_shape() {
        let v = json!({
            "code": 200, "sgc": false, "sfy": true, "qfy": false,
            "lrc": {"version": 1, "lyric": "[00:01.00]line one"},
            "tlyric": {"version": 1, "lyric": "[00:01.00]译词"},
            "klyric": {"version": 0, "lyric": ""},
            "yrc": {"version": 0, "lyric": ""},
            "romalrc": {"version": 0, "lyric": ""}
        });
        let parsed = parse_lyric_response(&v, 10_000);
        assert!(parsed.sfy);
        assert_eq!(parsed.lrc.lines.len(), 1);
        assert_eq!(parsed.tlyric.lines[0].text, "译词");
        assert!(!parsed.klyric.has_content);
        assert!(!parsed.yrc.has_content);
    }
}
