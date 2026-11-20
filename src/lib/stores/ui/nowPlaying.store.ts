// 全屏大播放与解码信息面板的显隐。
// 两者都是覆盖层：大播放承接 mini 条展开，解码面板由快捷键呼出。
import { writable } from "svelte/store";

/** 全屏大播放浮层 */
export const nowPlayingOpen = writable(false);
/** 解码信息面板（音频格式 / 解码方式 / 输出路径） */
export const decodePanelOpen = writable(false);

export function openNowPlaying() {
  nowPlayingOpen.set(true);
}
export function closeNowPlaying() {
  nowPlayingOpen.set(false);
}
export function toggleNowPlaying() {
  nowPlayingOpen.update((v) => !v);
}

export function openDecodePanel() {
  decodePanelOpen.set(true);
}
export function closeDecodePanel() {
  decodePanelOpen.set(false);
}
export function toggleDecodePanel() {
  decodePanelOpen.update((v) => !v);
}

/** ESC 或点击遮罩：关掉所有覆盖层，返回普通界面。 */
export function closeOverlays() {
  nowPlayingOpen.set(false);
  decodePanelOpen.set(false);
}
