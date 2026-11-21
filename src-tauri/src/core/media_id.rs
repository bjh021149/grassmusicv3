//! 内容身份 `media_id` 的生成规则。
//!
//! `media_id` 认的是「这首歌/这张专辑/这个歌手/这个歌单」，而不是某个文件。
//! 同一首歌存在本地、OpenList、网易三个位置时，三者共用同一个 `media_id`，
//! 「存在哪儿」交给 `version` 表。
//!
//! 规则（分隔符是 ASCII Unit Separator `\u{1f}`）：
//! ```text
//! song     = sha256(name \x1f album \x1f singer)
//! album    = sha256(album \x1f singer)
//! singer   = sha256(singer)
//! playlist = sha256(name)
//! ```
//! 用分隔符而不是直接拼接，是为了让 `("ab","c")` 与 `("a","bc")` 得到不同的 id。
//!
//! 归一化只做三件事：去首尾空白、折叠内部连续空白、转小写。
//! **不做**去口音 / 去冠词 —— 那属于排序与检索口径（`helper::string::normalize_name`），
//! 拿来做身份会让「The Beatles」和「Beatles」变成同一张专辑，反而抹掉真实信息。

use sha2::{Digest, Sha256};

/// 身份归一化：去首尾空白、折叠内部空白、转小写。
pub fn normalize_for_id(raw: &str) -> String {
    raw.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase()
}

fn hash_parts(parts: &[&str]) -> String {
    let mut joined = String::new();
    for (i, part) in parts.iter().enumerate() {
        if i > 0 {
            joined.push('\u{1f}');
        }
        joined.push_str(&normalize_for_id(part));
    }
    let mut h = Sha256::new();
    h.update(joined.as_bytes());
    format!("{:x}", h.finalize())
}

/// 歌曲：名字 + 专辑名 + 歌手名。
pub fn song_id(name: &str, album_name: &str, singer_name: &str) -> String {
    hash_parts(&[name, album_name, singer_name])
}

/// 专辑：专辑名 + 歌手名。
pub fn album_id(album_name: &str, singer_name: &str) -> String {
    hash_parts(&[album_name, singer_name])
}

/// 歌手：歌手名。
pub fn singer_id(singer_name: &str) -> String {
    hash_parts(&[singer_name])
}

/// 播放列表：列表名。
pub fn playlist_id(name: &str) -> String {
    hash_parts(&[name])
}

/// 曲目类型。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MediaKind {
    Song,
    Album,
    Singer,
    Playlist,
}

impl MediaKind {
    pub fn as_str(&self) -> &'static str {
        match self {
            MediaKind::Song => "song",
            MediaKind::Album => "album",
            MediaKind::Singer => "singer",
            MediaKind::Playlist => "playlist",
        }
    }

    pub fn from_str(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "song" => Some(MediaKind::Song),
            "album" => Some(MediaKind::Album),
            "singer" | "artist" => Some(MediaKind::Singer),
            "playlist" => Some(MediaKind::Playlist),
            _ => None,
        }
    }

    /// 按类型选规则算 id。歌曲/专辑缺歌手时用空串参与哈希，保持确定性。
    pub fn media_id(&self, name: &str, album_name: &str, singer_name: &str) -> String {
        match self {
            MediaKind::Song => song_id(name, album_name, singer_name),
            MediaKind::Album => album_id(name, singer_name),
            MediaKind::Singer => singer_id(name),
            MediaKind::Playlist => playlist_id(name),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_are_64_lower_hex() {
        for id in [
            song_id("稻香", "魔杰座", "周杰伦"),
            album_id("魔杰座", "周杰伦"),
            singer_id("周杰伦"),
            playlist_id("我喜欢的音乐"),
        ] {
            assert_eq!(id.len(), 64, "id 必须是 64 位");
            assert!(id.chars().all(|c| c.is_ascii_digit() || ('a'..='f').contains(&c)));
        }
    }

    #[test]
    fn rules_are_distinct_and_deterministic() {
        let song = song_id("稻香", "魔杰座", "周杰伦");
        let album = album_id("魔杰座", "周杰伦");
        let singer = singer_id("周杰伦");
        // 同名不同类不能撞。
        assert_ne!(song, album);
        assert_ne!(album, singer);
        // 同名同类必须稳定。
        assert_eq!(song, song_id("稻香", "魔杰座", "周杰伦"));
    }

    #[test]
    fn separator_prevents_concatenation_collision() {
        // 若直接拼接，这两组都会变成 "abc"。
        assert_ne!(song_id("ab", "c", ""), song_id("a", "bc", ""));
        assert_ne!(album_id("ab", "c"), album_id("a", "bc"));
    }

    #[test]
    fn normalization_is_whitespace_and_case_only() {
        assert_eq!(song_id("  稻香 ", "魔杰座", "周杰伦"), song_id("稻香", "魔杰座", "周杰伦"));
        assert_eq!(singer_id("Taylor   Swift"), singer_id("taylor swift"));
        // 不动口音与冠词：The Beatles ≠ Beatles（这是刻意的）。
        assert_ne!(singer_id("The Beatles"), singer_id("Beatles"));
    }

    #[test]
    fn kind_parses_and_dispatches() {
        assert_eq!(MediaKind::from_str("ARTIST"), Some(MediaKind::Singer));
        assert_eq!(MediaKind::from_str("movie"), None);
        assert_eq!(MediaKind::Singer.media_id("周杰伦", "", ""), singer_id("周杰伦"));
        assert_eq!(MediaKind::Playlist.media_id("最爱", "", ""), playlist_id("最爱"));
    }
}
