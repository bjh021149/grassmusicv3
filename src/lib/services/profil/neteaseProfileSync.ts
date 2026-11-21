/**
 * 默认档案 ↔ 网易账号资料。
 *
 * 名字 / 头像 / 背景三项各自独立，规则统一：
 * - 有 cookie（loginProfile 拿到资料）：只填充「仍是默认值 / 空」的那一项；
 *   用户手动改过的项保留，不被覆盖。
 * - 没有 cookie（loginProfile 返回 null）：什么都不动，用默认的或用户手动设定的值。
 *
 * 关键：三项不能捆绑判断。旧的「名字和头像都默认才替换」会在用户只改了名字
 * 时连头像也拿不到；背景旧的「拉到就无条件覆盖」又会冲掉用户手动设定的背景。
 * 现在每项只看自己是不是默认，互不牵连。
 *
 * 幂等：填充后名字不再是 'Default'、头像/背景非空，下次启动自然跳过。
 */
import { get } from "svelte/store";
import { t } from "#lib/i18n";
import { musicApi } from "#lib/services/musicapi";
import { profilSelector } from "#lib/stores/profil/profil.store";
import { settingsStore } from "#lib/stores/settings/settings.store";
import { toasts } from "#lib/stores/ui/toast.store";

/** 网易 CDN 的地址实测有 http 版；升级成 https 避免 webview 混合内容拦截。 */
function httpsCdn(url: string | null | undefined): string | null {
  if (!url?.trim()) return null;
  return url.trim().replace(/^http:\/\//i, "https://");
}

export type NeteaseProfileSyncResult = "updated" | "skipped" | "failed";

/**
 * @param notify 是否弹成功提示（启动初始化时可关掉，接入配置保存后保留）。
 */
export async function syncNeteaseProfileIfDefault(
  notify = true,
): Promise<NeteaseProfileSyncResult> {
  try {
    // 没有 cookie / 未登录 → 后端返回 null → 直接跳过，保持默认或用户手动设定的值。
    const info = await musicApi.loginProfile();
    if (!info?.nickname?.trim()) return "skipped";

    const profil = get(profilSelector).profilSelected;
    if (!profil) return "skipped";

    // 三项各自独立：仅当该项还是默认值/空时才用网易资料填充。
    const nameIsDefault = profil.name.trim() === "Default";
    const avatarIsDefault = !profil.avatar?.trim();
    const bgIsDefault = !get(settingsStore).netease_background_url.trim();

    const nextName = nameIsDefault ? info.nickname.trim() : profil.name;
    const nextAvatar = avatarIsDefault
      ? (httpsCdn(info.avatar_url) ?? profil.avatar ?? null)
      : (profil.avatar ?? null);

    // 背景：仅当为空（用户没手动设过）才填，绝不覆盖手动设定的背景。
    const bg = httpsCdn(info.background_url);
    if (bgIsDefault && bg) {
      void settingsStore.set("netease_background_url", bg);
    }

    // 名字/头像都没变（只有背景被填充）时无需写库，也不弹提示。
    if (nextName === profil.name && nextAvatar === (profil.avatar ?? null)) {
      return "skipped";
    }

    await profilSelector.updateProfile(
      profil.id,
      nextName,
      profil.color,
      nextAvatar,
    );

    if (notify) {
      toasts.push({
        type: "success",
        title: get(t)("music_services.title"),
        message: get(t)("music_services.profile_synced"),
      });
    }
    return "updated";
  } catch {
    // 服务不可达 / 未登录：保持现状，离线功能不受影响。
    return "failed";
  }
}
