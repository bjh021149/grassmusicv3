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

use serde::Serialize;
use serde_json::{json, Value};

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct LyricWord {
    /// Start time of this word, in ms (absolute within the song).
    pub start_ms: u64,
    pub duration_ms: u64,
    pub word: String,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct LyricLine {
    pub start_ms: u64,
    /// End time = next line's start; last line falls back to song duration.
    pub end_ms: u64,
    pub text: String,
    /// Only populated when parsing YRC (word-by-word) lyrics.
    #[serde(skip_serializing_if = "Vec::is_empty", default)]
    pub words: Vec<LyricWord>,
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
    let (ms, p) = digits(i, b)?;
    if p >= b.len() || b[p] != b']' { return None; }
    Some((min.saturating_mul(60_000).saturating_add(sec.saturating_mul(1000)).saturating_add(ms), p + 1))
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
                    let word = pending.trim().to_string();
                    if !word.is_empty() {
                        words.push(LyricWord { start_ms: ws, duration_ms: wd, word });
                    }
                    pending.clear();
                    i += end;
                    continue;
                }
            }
            let ch = body[i..].chars().next().unwrap();
            if !ch.is_whitespace() {
                pending.push(ch);
            }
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

    ParsedLyric {
        sgc: v.get("sgc").and_then(|x| x.as_bool()).unwrap_or(false),
        sfy: v.get("sfy").and_then(|x| x.as_bool()).unwrap_or(false),
        qfy: v.get("qfy").and_then(|x| x.as_bool()).unwrap_or(false),
        lrc: mk(&lrc_raw, parse_lrc(&lrc_raw, duration_ms)),
        tlyric: mk(&tlyric_raw, parse_lrc(&tlyric_raw, duration_ms)),
        // klyric uses a different (WAP) timeline; expose raw + flag only.
        klyric: mk(&klyric_raw, Vec::new()),
        yrc: mk(&yrc_raw, parse_yrc(&yrc_raw, duration_ms)),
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
        // NOTE: the fractional part is parsed as literal milliseconds (Flutter
        // `int.parse(group(3))`), NOT hundredths of a second. "[00:03.50]" = 3050ms.
        assert_eq!((lines[0].start_ms, lines[0].text.clone(), lines[0].end_ms), (1000, "A".into(), 2000));
        assert_eq!((lines[1].start_ms, lines[1].text.clone(), lines[1].end_ms), (2000, "B".into(), 3050));
        assert_eq!(lines[2].start_ms, 3050);
        assert_eq!(lines[3].start_ms, 5000);
        assert_eq!(lines[3].end_ms, 7000); // last line closes at duration
    }

    #[test]
    fn parses_translation_track() {
        let input = "[00:20.80]\n[00:40.96]中速\n[00:41.51]小行板";
        let lines = parse_lrc(input, 60_000);
        assert_eq!(lines.len(), 2);
        assert_eq!(lines[0].text, "中速");
        // "[00:40.96]" → 40s + 96ms (literal ms, same as Flutter).
        assert_eq!(lines[0].start_ms, 40_096);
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
