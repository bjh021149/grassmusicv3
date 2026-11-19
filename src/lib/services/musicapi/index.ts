/**
 * Frontend bindings for the three music backends.
 * Tauri command names must match `src-tauri/src/musicapi/commands.rs`.
 */
import { invoke } from '@tauri-apps/api/core';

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
  playlistDetail: <T = any>(id: string) => invoke<T>('netease_playlist_detail', { id }),
  userPlaylists: <T = any>(uid: string) => invoke<T>('netease_user_playlists', { uid }),
  /** Write a Netease song straight into the metadata index. */
  songToMeta: <T = any>(song: any, mediaId = '') =>
    invoke<T>('netease_song_to_meta', { song, mediaId }),

  // AList / OpenList
  alistLogin: <T = any>() => invoke<T>('alist_login'),
  alistList: <T = any[]>(path: string) => invoke<T>('alist_list_directory', { path }),
  alistFileUrl: (path: string) => invoke<string>('alist_get_file_url', { path }),
  alistSearch: <T = any[]>(keywords: string, path = '/') =>
    invoke<T>('alist_search', { keywords, path }),

  // Metadata service
  metaSearch: <T = any>(q: string, kind = '', limit = 20) =>
    invoke<T>('meta_search', { q, kind, limit }),
  metaGet: <T = any>(mediaId: string) => invoke<T>('meta_get', { mediaId }),
  metaVersions: <T = any>(mediaId: string) => invoke<T>('meta_versions', { mediaId }),
  metaWrite: <T = any>(records: any) => invoke<T>('meta_write', { records }),
  versionWrite: <T = any>(versions: any) => invoke<T>('version_write', { versions }),
};

export default musicApi;
