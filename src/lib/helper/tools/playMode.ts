/**
 * 播放模式：顺序 / 列表循环 / 单曲循环 / 随机。
 *
 * 界面只留一个循环按钮，而不是「随机」「循环」各一个：两者互斥，
 * 合成一个按钮后循环一圈正好覆盖四种模式。
 */

export const PLAY_MODES = ["sequence", "repeat_all", "repeat_one", "shuffle"] as const;
export type PlayMode = (typeof PLAY_MODES)[number];
export type RepeatMode = "off" | "one" | "all";

/** 当前状态归到哪一种播放模式（随机优先）。 */
export function currentPlayMode(isShuffled: boolean, repeatMode: RepeatMode): PlayMode {
  if (isShuffled) return "shuffle";
  if (repeatMode === "one") return "repeat_one";
  if (repeatMode === "all") return "repeat_all";
  return "sequence";
}

export function nextPlayMode(mode: PlayMode): PlayMode {
  return PLAY_MODES[(PLAY_MODES.indexOf(mode) + 1) % PLAY_MODES.length];
}

/** 模式对应的两个底层开关。 */
export function playModeFlags(mode: PlayMode): { isShuffled: boolean; repeatMode: RepeatMode } {
  return {
    isShuffled: mode === "shuffle",
    repeatMode: mode === "repeat_one" ? "one" : mode === "repeat_all" ? "all" : "off",
  };
}

export function playModeIcon(mode: PlayMode): string {
  if (mode === "shuffle") return "material-symbols-light:shuffle-rounded";
  if (mode === "repeat_one") return "material-symbols-light:repeat-one-rounded";
  return "material-symbols-light:repeat-rounded";
}

export function playModeLabelKey(mode: PlayMode): string {
  if (mode === "shuffle") return "player.shuffle";
  if (mode === "repeat_one") return "player.repeat_one";
  if (mode === "repeat_all") return "player.repeat_all";
  return "player.mode_sequence";
}