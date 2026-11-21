/**
 * 网易歌曲 → 播放队列 → 播放器。
 *
 * 网易的歌不在本地库里，所以用逻辑路径 `netease://<id>/<标题>` 表示：
 * 后端据此在播放时向网易取 CDN 直链，并复用远端的边下边播缓存。
 * 一首歌所属列表的「上下文」整份入队，点哪首就从哪首开始。
 */
import { toQueue } from "#lib/mapper/queue/mapQueueTrack";
import { handlePlayTrack } from "#lib/actions/player/PlayerAction";
import { musicApi } from "#lib/services/musicapi";
import { withTimeout } from "#lib/helper/tools/asyncTools";
import type { QueueTrack } from "#lib/types/db/queue/QueueTrack";

export type NeteaseSong = {
  id: number;
  name: string;
  artists?: { name: string }[];
  ar?: { name: string }[];
  album?: { name: string; picUrl?: string };
  al?: { name: string; picUrl?: string };
  duration?: number;
  dt?: number;
};

export const songPath = (song: NeteaseSong): string =>
  `netease://${song.id}/${encodeURIComponent(song.name || String(song.id))}`;

export const artistOf = (song: NeteaseSong): string =>
  (song.artists ?? song.ar ?? []).map((a) => a.name).join(" / ");

export const albumOf = (song: NeteaseSong): string => song.al?.name ?? song.album?.name ?? "";

export const coverOf = (song: NeteaseSong): string | undefined =>
  song.al?.picUrl ?? song.album?.picUrl ?? undefined;

export const durationOf = (song: NeteaseSong): number => song.duration ?? song.dt ?? 0;

/**
 * `/search` 的曲目只带 `album.picId`，没有可用图片 URL；`/song/detail` 才有 `al.picUrl`。
 *
 * 封面必须写回歌曲对象本身：行内展示和入队播放读同一份数据，不再各维护一张
 * `id → url` 映射表（那样搜索行有图、播放条却是默认占位图）。
 */
export async function withNeteaseCovers<T extends NeteaseSong>(songs: T[]): Promise<T[]> {
  const missing = songs.filter((s) => s && !coverOf(s));
  if (!missing.length) return songs;

  const byId = new Map<string, string>();
  for (let i = 0; i < missing.length; i += 60) {
    const ids = missing.slice(i, i + 60).map((s) => String(s.id)).join(",");
    try {
      const detail = await withTimeout(musicApi.songDetail<any>(ids), 2500);
      for (const s of (detail?.songs ?? [])) {
        const url = s?.al?.picUrl ?? s?.album?.picUrl;
        if (url) byId.set(String(s.id), url);
      }
    } catch {
      // 详情接口不可用：保留原对象，播放/展示按无封面降级。
    }
  }

  if (!byId.size) return songs;
  return songs.map((s) => {
    const url = byId.get(String(s.id));
    if (!url || coverOf(s)) return s;
    return { ...s, al: { name: s.al?.name ?? s.album?.name ?? "", picUrl: url } };
  });
}

export function toNeteaseQueue(songs: NeteaseSong[]): QueueTrack[] {
  return toQueue(
    songs
      .filter((s) => s && typeof s.id === "number")
      .map((s) => ({
        path: songPath(s),
        title: s.name,
        artist: artistOf(s) || undefined,
        duration: durationOf(s) / 1000 || undefined,
        cover: coverOf(s),
      })),
  );
}

/** 整份歌单入队，从 `index` 首开始播。 */
export async function playNeteaseSongs(songs: NeteaseSong[], index = 0): Promise<void> {
  // 搜索结果没有封面 URL；入队前统一补齐，播放条与大播放层才有图。
  const queue = toNeteaseQueue(await withNeteaseCovers(songs));
  if (!queue.length) return;
  const i = Math.max(0, Math.min(index, queue.length - 1));
  await handlePlayTrack(queue[i].path, queue);
}
