/**
 * 当前曲目封面的统一取法。
 *
 * 在线曲目（netease://）不在本地库里，没有内嵌封面，但队列项带着
 * 图片 URL；播放条与大播放层都必须先认它，否则永远落到默认占位图。
 * 本地曲目的队列封面可能是裸磁盘路径，不能直接给 <img> 用，仍走内嵌图。
 */
export function playbackCover(
  queued: string | null | undefined,
  embedded: string | null | undefined,
): string {
  if (queued && /^(https?:|data:|blob:|asset:)/i.test(queued)) return queued;
  return embedded && embedded !== "/images/no-cd.png" ? embedded : "/images/no-cd.png";
}
