/**
 * 统一媒体模型的前端封装：metadata / version / userdata。
 *
 * 命令名与三张表一一对应，见 `src-tauri/src/commands/catalog/catalog_command.rs`。
 * media_id 的算规则在后端 `core::media_id`，前端**不要**自己拼字符串，
 * 一律走 `mediaId()` —— 规则只能有一份。
 */
import { invoke } from '@tauri-apps/api/core';

export type MediaKind = 'song' | 'singer' | 'album' | 'playlist';

export interface MediaMetadata {
  media_id: string;
  type: MediaKind;
  name: string;
  name_normalized: string;
  album_name: string | null;
  singer_name: string | null;
  album_media_id: string | null;
  singer_media_id: string | null;
  year: number | null;
  description: string | null;
  track_count: number | null;
  track_ids: string | null;
  duration_ms: number | null;
  cover_url: string | null;
  cover_override: string | null;
  extra: string | null;
  created_at: string;
  updated_at: string | null;
}

export interface MediaVersion {
  id: number;
  media_id: string;
  uri: string;
  kind: string;
  format: string | null;
  bitrate: number | null;
  sample_rate: number | null;
  size: number | null;
  duration_ms: number | null;
  source: string | null;
  version_label: string | null;
  is_primary: number;
  created_at: string;
  last_seen_at: string | null;
}

export interface MediaUserData {
  media_id: string;
  profil_id: number;
  view_count: number;
  play_count: number;
  position_ms: number;
  duration_ms: number | null;
  progress_updated_at: string | null;
  total_listen_ms: number;
  first_viewed_at: string | null;
  last_viewed_at: string | null;
  first_played_at: string | null;
  last_played_at: string | null;
  extra: string | null;
}

export interface MediaUserDataStats {
  tracked: number;
  total_views: number;
  total_plays: number;
  total_listen_ms: number;
  last_played_media_id: string | null;
}

export type UserdataListMode = 'top' | 'recent_played' | 'recent_viewed';

export interface UserdataListRow {
  media_id: string;
  userdata: MediaUserData;
  name: string | null;
  type: MediaKind | null;
  cover: string | null;
}

export interface VersionPayload {
  media_id: string;
  uri: string;
  kind: string;
  format?: string | null;
  bitrate?: number | null;
  sample_rate?: number | null;
  size?: number | null;
  duration_ms?: number | null;
  source?: string | null;
  version_label?: string | null;
  is_primary?: boolean;
}

/** 展示用封面：用户覆盖优先，其次来源封面。 */
export function displayCover(m: Pick<MediaMetadata, 'cover_override' | 'cover_url'>): string | null {
  return (m.cover_override && m.cover_override.trim()) || m.cover_url || null;
}

export const catalogApi = {
  /** 按统一规则算 media_id（歌曲需要专辑 + 歌手）。 */
  mediaId: (kind: MediaKind, name: string, album = '', singer = '') =>
    invoke<string>('catalog_media_id', { kind, name, album, singer }),

  // ── metadata ──
  get: (mediaId: string) => invoke<MediaMetadata | null>('catalog_metadata_get', { mediaId }),
  search: (q: string, kind?: MediaKind, limit = 30) =>
    invoke<MediaMetadata[]>('catalog_metadata_search', { q, kind: kind ?? null, limit }),
  list: (kind: MediaKind, limit = 50, offset = 0) =>
    invoke<MediaMetadata[]>('catalog_metadata_list', { kind, limit, offset }),
  upsert: (record: Partial<MediaMetadata> & { type: MediaKind; name: string }) =>
    invoke<MediaMetadata>('catalog_metadata_upsert', { record }),
  setCover: (mediaId: string, cover: string | null) =>
    invoke<number>('catalog_metadata_set_cover', { mediaId, cover }),
  remove: (mediaId: string) => invoke<number>('catalog_metadata_delete', { mediaId }),

  // ── playlist ──
  upsertPlaylist: (
    name: string,
    opts: { description?: string | null; coverUrl?: string | null; trackIds?: string[]; profilId?: number } = {},
  ) =>
    invoke<MediaMetadata>('catalog_playlist_upsert', {
      name,
      description: opts.description ?? null,
      coverUrl: opts.coverUrl ?? null,
      trackIds: opts.trackIds ?? [],
      profilId: opts.profilId ?? null,
    }),
  setPlaylistTracks: (mediaId: string, trackIds: string[]) =>
    invoke<MediaMetadata>('catalog_playlist_set_tracks', { mediaId, trackIds }),

  // ── version ──
  addVersion: (payload: VersionPayload) => invoke<MediaVersion>('catalog_version_add', { payload }),
  versions: (mediaId: string) => invoke<MediaVersion[]>('catalog_versions', { mediaId }),
  setPrimaryVersion: (id: number) => invoke<MediaVersion | null>('catalog_version_set_primary', { id }),
  removeVersion: (id: number) => invoke<boolean>('catalog_version_remove', { id }),
  /** 路径 → media_id（不认路时 null）。 */
  ensurePath: (path: string) => invoke<string | null>('catalog_ensure_path', { path }),
  /** 浏览一首歌：补 metadata + 记一次 view（传原始 song 对象）。 */
  songView: (song: unknown, profilId?: number) =>
    invoke<MediaUserData | null>('catalog_song_view', { song, profilId: profilId ?? null }),

  // ── userdata ──
  userdata: (mediaId: string, profilId: number) =>
    invoke<MediaUserData | null>('catalog_userdata_get', { mediaId, profilId }),
  recordView: (mediaId: string, profilId?: number) =>
    invoke<MediaUserData | null>('catalog_userdata_record_view', { mediaId, profilId: profilId ?? null }),
  recordPlay: (mediaId: string, profilId?: number) =>
    invoke<MediaUserData | null>('catalog_userdata_record_play', { mediaId, profilId: profilId ?? null }),
  saveProgress: (
    mediaId: string,
    positionMs: number,
    opts: { profilId?: number; durationMs?: number | null; listenedMs?: number } = {},
  ) =>
    invoke<MediaUserData | null>('catalog_userdata_save_progress', {
      mediaId,
      profilId: opts.profilId ?? null,
      positionMs,
      durationMs: opts.durationMs ?? null,
      listenedMs: opts.listenedMs ?? 0,
    }),
  stats: (profilId: number) => invoke<MediaUserDataStats>('catalog_userdata_stats', { profilId }),
  /** 最常播放 / 最近播放 / 最近浏览。 */
  userdataList: (profilId: number, mode: UserdataListMode = 'top', limit = 50) =>
    invoke<UserdataListRow[]>('catalog_userdata_list', { profilId, mode, limit }),
  clear: (mediaId: string, profilId: number) =>
    invoke<number>('catalog_userdata_clear', { mediaId, profilId }),
};

export default catalogApi;
