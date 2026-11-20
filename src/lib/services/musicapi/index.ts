/**
 * Frontend bindings for the three music backends.
 * Tauri command names must match `src-tauri/src/musicapi/commands.rs`.
 */
import { invoke } from '@tauri-apps/api/core';

/** Structured lyric line, ported from grassMusicV2 (ms timestamps). */
export interface LyricWord {
  start_ms: number;
  duration_ms: number;
  word: string;
}
export interface LyricLine {
  start_ms: number;
  end_ms: number;
  text: string;
  words?: LyricWord[];
}
export interface LyricTrack {
  raw: string;
  lines: LyricLine[];
  has_content: boolean;
}
export interface ParsedLyric {
  sgc: boolean;
  sfy: boolean;
  qfy: boolean;
  lrc: LyricTrack;
  tlyric: LyricTrack;
  klyric: LyricTrack;
  yrc: LyricTrack;
  romalrc: LyricTrack;
  meta: string;
}

/** Turn a Uint8Array / number[] into the plain number[] Tauri expects for Vec<u8>. */
const toBytes = (bytes: Uint8Array | number[]): number[] =>
  bytes instanceof Uint8Array ? Array.from(bytes) : bytes;

export const musicApi = {
  /** Status of Netease / AList / metadata service. */
  status: <T = any>() => invoke<T>('music_status'),
  newMediaId: () => invoke<string>('music_new_media_id'),

  // Netease
  search: <T = any>(keywords: string, kind = 1, limit = 30, offset = 0) =>
    invoke<T>('netease_search', { keywords, kind, limit, offset }),
  dailySongs: <T = any>() => invoke<T>('netease_daily_songs'),
  songDetail: <T = any>(ids: string) => invoke<T>('netease_song_detail', { ids }),
  songUrl: <T = any>(id: string, level = 'excellent') =>
    invoke<T>('netease_song_url', { id, level }),
  lyric: <T = any>(id: string) => invoke<T>('netease_lyric', { id }),
  /** `/lyric/new` parsed into lrc/translation/karaoke/yrc/romaji tracks. */
  lyricParsed: (id: string, durationMs = 0) =>
    invoke<ParsedLyric>('netease_lyric_parsed', { id, durationMs }),
  playlistDetail: <T = any>(id: string) => invoke<T>('netease_playlist_detail', { id }),
  userPlaylists: <T = any>(uid: string) => invoke<T>('netease_user_playlists', { uid }),
  /** Logged-in Netease uid, null if not logged in. */
  currentUid: () => invoke<number | null>('netease_current_uid'),
  /** Ids of liked songs; omit uid to use the logged-in session (reliable view). */
  likedIds: (uid?: number | null) => invoke<number[]>('netease_liked_ids', { uid: uid ?? null }),
  /** Like / unlike a song. */
  setLike: (id: number, like: boolean) => invoke<any>('netease_set_like', { id, like }),
  /** Write a Netease song straight into the metadata index. */
  songToMeta: <T = any>(song: any, mediaId = '') =>
    invoke<T>('netease_song_to_meta', { song, mediaId }),

  // AList / OpenList
  alistLogin: <T = any>() => invoke<T>('alist_login'),
  alistList: <T = any[]>(path: string) => invoke<T>('alist_list_directory', { path }),
  alistFileUrl: (path: string) => invoke<string>('alist_get_file_url', { path }),
  alistSearch: <T = any[]>(keywords: string, path = '/') =>
    invoke<T>('alist_search', { keywords, path }),
  /** Upload bytes as a file into a directory (mirrors Flutter uploadFile). */
  alistUpload: <T = any>(dirPath: string, filename: string, bytes: Uint8Array | number[]) =>
    invoke<T>('alist_upload', { dirPath, filename, bytes: toBytes(bytes) }),
  /** Save UTF-8 text (lyrics/metadata) as a file. */
  alistSaveText: <T = any>(baseName: string, content: string, ext: string, parentPath: string) =>
    invoke<T>('alist_save_text', { baseName, content, ext, parentPath }),

  // Metadata service
  metaSearch: <T = any>(q: string, kind = '', limit = 20) =>
    invoke<T>('meta_search', { q, kind, limit }),
  metaGet: <T = any>(mediaId: string) => invoke<T>('meta_get', { mediaId }),
  metaVersions: <T = any>(mediaId: string) => invoke<T>('meta_versions', { mediaId }),
  metaWrite: <T = any>(records: any) => invoke<T>('meta_write', { records }),
  versionWrite: <T = any>(versions: any) => invoke<T>('version_write', { versions }),

  // local -> cloud sync flow
  /** Deterministic media id = sha256(pure name), 64 lowercase hex. */
  flowMediaId: (name: string) => invoke<string>('flow_media_id', { name }),
  /** Sync one song: netease download -> alist upload -> meta/version write. */
  flowSyncSong: <T = any>(neteaseId: string, level = 'standard', uploadAssets = true) =>
    invoke<T>('flow_sync_song', { neteaseId, level, uploadAssets }),
  /** Batch sync; each song reports success/failure independently. */
  flowSyncSongs: <T = any>(neteaseIds: string[], level = 'standard', uploadAssets = true) =>
    invoke<T>('flow_sync_songs', { neteaseIds, level, uploadAssets }),
};

export default musicApi;
