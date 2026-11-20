/**
 * 网易歌曲 → 播放队列 → 播放器。
 *
 * 网易的歌不在本地库里，所以用逻辑路径 `netease://<id>/<标题>` 表示：
 * 后端据此在播放时向网易取 CDN 直链，并复用远端的边下边播缓存。
 * 一首歌所属列表的「上下文」整份入队，点哪首就从哪首开始。
 */
import { toQueue } from "#lib/mapper/queue/mapQueueTrack";
import { handlePlayTrack } from "#lib/actions/player/PlayerAction";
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
  const queue = toNeteaseQueue(songs);
  if (!queue.length) return;
  const i = Math.max(0, Math.min(index, queue.length - 1));
  await handlePlayTrack(queue[i].path, queue);
}
