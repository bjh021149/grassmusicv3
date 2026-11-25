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
  /** 已按时间贴好的 `tlyric` 译文（整行）；没有翻译时字段缺失。 */
  translation?: string;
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

export interface LikedOpenlistSyncProgress {
  running: boolean;
  total: number;
  current_index: number;
  current_title: string;
  current_artist: string;
  success_count: number;
  skipped_count: number;
  error_count: number;
  status: 'syncing' | 'waiting_delay' | 'waiting_backoff' | 'completed' | 'cancelled' | 'error' | 'cancelling';
  message?: string | null;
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
  /** Daily recommended playlists — the personalized subset (can be as few as 6). */
  recommendResource: <T = any>() => invoke<T>('netease_recommend_resource'),
  /** Public recommendation pool; fills the home wall. No login needed. */
  personalizedPlaylist: <T = any>(limit = 30) =>
    invoke<T>('netease_personalized_playlist', { limit }),
  /** "Not interested" on a daily song; returns the replacement song in `data`. */
  recommendDislike: <T = any>(id: number) => invoke<T>('netease_recommend_dislike', { id }),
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
  /** Logged-in Netease display name / avatar / profile-panel background; null when not logged in. */
  loginProfile: () => invoke<{
    user_id: number;
    nickname: string;
    avatar_url: string | null;
    background_url: string | null;
  } | null>('netease_login_profile'),
  /** Ids of liked songs; omit uid to use the logged-in session (reliable view). */
  likedIds: (uid?: number | null) => invoke<number[]>('netease_liked_ids', { uid: uid ?? null }),
  /** Like / unlike a song. */
  setLike: (id: number, like: boolean) => invoke<any>('netease_set_like', { id, like }),
  /** 收藏或取消收藏网易云歌单 (t: 1: 收藏, 2: 取消收藏). */
  playlistSubscribe: (id: number, t: 1 | 2) =>
    invoke<any>('netease_playlist_subscribe', { id, t }),
  /** 对网易云歌单添加或删除歌曲 (op: 'add' | 'del', pid: 歌单id, tracks: 歌曲id多个用逗号隔开). */
  playlistManipulateTracks: (op: 'add' | 'del', pid: number, tracks: string) =>
    invoke<any>('netease_playlist_manipulate_tracks', { op, pid, tracks }),
  /** Mirror the whole Netease likelist into the local "Liked tracks" table (incremental). */
  syncLikedTracks: (profilId: number) =>
    invoke<{ total: number; removed: number }>('netease_sync_liked_tracks', { profilId }),
  /**
   * Add/remove one Netease song in the local "Liked tracks" table (♥ button).
   * `track` 带上展示字段：点完心要把它直接插进列表，不再重读整张表。
   */
  likeTrackLocal: (profilId: number, id: number, like: boolean) =>
    invoke<{
      path?: string;
      paths?: string[];
      removed?: number;
      liked: boolean;
      track?: {
        path: string;
        title?: string | null;
        artist?: string | null;
        album?: string | null;
        duration?: number | null;
        thumbnail_path?: string | null;
      };
    }>('netease_like_track_local', { profilId, id, like }),
  /** Write a Netease song straight into the metadata index. */
  songToMeta: <T = any>(song: any, mediaId = '') =>
    invoke<T>('netease_song_to_meta', { song, mediaId }),

  // Unified playlist directory (local + cloud)
  /** Sync the user's Netease playlists (metadata only) into `playlist_sources`. */
  syncNeteasePlaylists: <T = any>(uid: string) =>
    invoke<T>('netease_sync_playlists', { uid }),
  /** List the unified directory; `kind` filters by source ('netease' | 'local'). */
  playlistSources: <T = any>(kind?: string | null) =>
    invoke<T>('playlist_sources_list', { kind: kind ?? null }),
  /** Resolve one directory row by remote id (cloud detail page). */
  playlistSourceByRemote: <T = any>(kind: string, remoteId: string) =>
    invoke<T>('playlist_source_by_remote', { kind, remoteId }),
  /** Register all local playlists into the unified directory (idempotent). */
  syncLocalPlaylists: (profilId: number) =>
    invoke<{ registered: number }>('playlist_sources_sync_local', { profilId }),
  /** Pin / unpin a unified playlist in the sidebar. */
  playlistSourcePin: (id: number, pinned: boolean) =>
    invoke<{ id: number; pinned: boolean }>('playlist_source_pin', { id, pinned }),
  /** Override a playlist cover; null clears back to the remote cover. */
  playlistSourceSetCover: (id: number, cover: string | null) =>
    invoke<{ id: number; cover: string | null }>('playlist_source_set_cover', { id, cover }),
  /** Lazy-load a cloud playlist's tracks on first open (cached thereafter).
   *  Accepts a registered `sourceId` or a `remoteId` (direct link, auto-registers). */
  neteasePlaylistTracks: <T = any>(
    opts: { sourceId?: number | null; remoteId?: string | null; force?: boolean },
  ) =>
    invoke<T>('netease_playlist_tracks', {
      sourceId: opts.sourceId ?? null,
      remoteId: opts.remoteId ?? null,
      force: opts.force ?? false,
    }),

  // AList / OpenList
  alistLogin: <T = any>() => invoke<T>('alist_login'),
  alistList: <T = any[]>(path: string) => invoke<T>('alist_list_directory', { path }),
  alistFileUrl: (path: string) => invoke<string>('alist_get_file_url', { path }),
  alistFileInfo: <T = any>(path: string) => invoke<T>('alist_get_file_info', { path }),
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
  /** Sync one song: netease download -> alist upload -> meta/version write. */
  flowSyncSong: <T = any>(neteaseId: string, level = 'standard', uploadAssets = true) =>
    invoke<T>('flow_sync_song', { neteaseId, level, uploadAssets }),
  /** Batch sync; each song reports success/failure independently. */
  flowSyncSongs: <T = any>(neteaseIds: string[], level = 'standard', uploadAssets = true) =>
    invoke<T>('flow_sync_songs', { neteaseIds, level, uploadAssets }),

  // Liked tracks -> Library & OpenList
  /** Sync all liked tracks to music library. */
  syncLikedTracksToLibrary: (profilId: number) =>
    invoke<number>('sync_liked_tracks_to_library', { profilId }),
  /** Sequentially sync liked tracks to OpenList with rate-limit and risk control protection. */
  syncLikedTracksToOpenlist: (profilId: number, level = 'standard') =>
    invoke<void>('sync_liked_tracks_to_openlist', { profilId, level }),
  /** Cancel active OpenList sync. */
  cancelLikedOpenlistSync: () =>
    invoke<void>('cancel_liked_openlist_sync'),
  /** Get current status of OpenList sync. */
  getLikedOpenlistSyncStatus: () =>
    invoke<LikedOpenlistSyncProgress | null>('get_liked_openlist_sync_status'),
};

export default musicApi;
