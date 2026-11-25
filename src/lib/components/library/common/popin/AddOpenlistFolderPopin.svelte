<script lang="ts">
  import Icon from "@iconify/svelte";
  import { invoke } from "@tauri-apps/api/core";
  import { portal } from "#lib/helper/portal";
  import { t, currentLocale } from "#lib/i18n";
  import { toasts } from "#lib/stores/ui/toast.store";
  import { musicApi } from "#lib/services/musicapi";

  type AlistItem = {
    name: string;
    size: number;
    is_dir: boolean;
    modified: string;
    thumb?: string;
  };

  let {
    open = $bindable(true),
    libraryId,
    onadded,
  }: {
    open: boolean;
    libraryId: number;
    onadded?: () => void;
  } = $props();

  let currentPath = $state("/");
  let customPath = $state("/");
  let items = $state<AlistItem[]>([]);
  let loading = $state(false);
  let adding = $state(false);
  let errorMsg = $state<string | null>(null);

  $effect(() => {
    if (open) {
      loadDir(currentPath);
    }
  });

  async function loadDir(path: string) {
    loading = true;
    errorMsg = null;
    const cleanPath = path.startsWith("/") ? path : `/${path}`;
    currentPath = cleanPath;
    customPath = cleanPath;

    try {
      const res = await musicApi.alistList<AlistItem[]>(cleanPath);
      items = Array.isArray(res) ? res : [];
      // Directories first, then alphabetically
      items.sort((a, b) => {
        if (a.is_dir === b.is_dir) {
          return a.name.localeCompare(b.name);
        }
        return a.is_dir ? -1 : 1;
      });
    } catch (e: any) {
      console.error("Failed to list OpenList dir:", e);
      errorMsg = typeof e === "string" ? e : (e?.message ?? "无法获取 OpenList 目录");
      items = [];
    } finally {
      loading = false;
    }
  }

  function handleGoUp() {
    if (currentPath === "/" || !currentPath) return;
    const trimmed = currentPath.replace(/\/+$/, "");
    const lastSlash = trimmed.lastIndexOf("/");
    const parent = lastSlash <= 0 ? "/" : trimmed.slice(0, lastSlash);
    loadDir(parent);
  }

  function handleEnterDir(item: AlistItem) {
    if (!item.is_dir) return;
    const next = currentPath === "/" ? `/${item.name}` : `${currentPath.replace(/\/+$/, "")}/${item.name}`;
    loadDir(next);
  }

  async function handleConfirmAdd() {
    let target = customPath.trim();
    if (!target) target = currentPath;

    // Normalize to openlist:// URI
    let openlistUri = target;
    if (openlistUri.startsWith("openlist://")) {
      // already uri
    } else {
      const norm = target.startsWith("/") ? target : `/${target}`;
      openlistUri = `openlist://${norm}`;
    }

    adding = true;
    try {
      await invoke("add_directory", { libraryId, directory: openlistUri });
      toasts.push({
        type: "success",
        title: "OpenList 文件夹已添加",
        message: `正在后台同步并扫描曲目: ${target}`,
      });
      onadded?.();
      open = false;
    } catch (e: any) {
      console.error("Failed to add OpenList directory:", e);
      const msg = typeof e === "string" ? e : (e?.message ?? "添加文件夹失败");
      toasts.push({
        type: "error",
        title: "添加 OpenList 文件夹失败",
        message: msg,
      });
    } finally {
      adding = false;
    }
  }

  // Split path for breadcrumbs
  const breadcrumbs = $derived(() => {
    const parts = currentPath.split("/").filter(Boolean);
    const crumbs = [{ name: "根目录 ( / )", path: "/" }];
    let acc = "";
    for (const p of parts) {
      acc += `/${p}`;
      crumbs.push({ name: p, path: acc });
    }
    return crumbs;
  });
</script>

<svelte:window onkeydown={(e) => e.key === "Escape" && (open = false)} />

<div use:portal>
  <div class="fixed inset-0 z-9995 flex items-center justify-center p-4">
    <button
      type="button"
      class="absolute inset-0 bg-black/60 backdrop-blur-sm cursor-default"
      onclick={() => (open = false)}
      aria-label={$t("common.close")}
    ></button>

    <div
      role="dialog"
      aria-modal="true"
      class="relative w-full max-w-2xl max-h-[85vh] flex flex-col overflow-hidden rounded-2xl text-(--rg-tx)
             bg-(--rg-carte) border border-(--rg-bd) dark:border-[#2a312d]
             shadow-[0_24px_60px_-12px_rgba(0,0,0,0.25)] dark:shadow-[0_30px_80px_-20px_rgba(0,0,0,0.9)]"
    >
      <!-- 头部 -->
      <div
        class="shrink-0 flex items-center gap-3 px-6 pt-5 pb-4 border-b border-(--rg-bd)
               bg-linear-135 from-sky-500/10 to-transparent to-60%"
      >
        <span
          class="w-10 h-10 rounded-xl shrink-0 flex items-center justify-center
                 bg-sky-500/15 border border-sky-500/30 text-sky-500"
        >
          <Icon icon="material-symbols:cloud-sync-outline-rounded" width="22" />
        </span>
        <div class="flex-1 min-w-0">
          <h2 class="text-[17px] font-extrabold tracking-[-0.01em] leading-tight text-(--rg-tx)">
            添加 OpenList 同步文件夹
          </h2>
          <p class="mt-0.5 text-xs text-(--rg-mu) truncate">
            支持自动识别整轨 CUE / FPL 分轨唱片并提取内嵌及目录封面
          </p>
        </div>
        <button
          type="button"
          class="-mr-1.5 w-8 h-8 shrink-0 rounded-[9px] flex items-center justify-center cursor-pointer transition-colors
                 text-(--rg-mu) hover:bg-(--rg-hover) hover:text-(--rg-tx)"
          onclick={() => (open = false)}
          title={$t("common.close")}
          aria-label={$t("common.close")}
        >
          <Icon icon="material-symbols:close-rounded" width="18" />
        </button>
      </div>

      <!-- 面包屑导航与路径输入 -->
      <div class="px-6 py-3 border-b border-(--rg-bd) bg-(--rg-creux) flex flex-col gap-2">
        <div class="flex items-center gap-1.5 overflow-x-auto text-xs py-1 smart-scroll">
          <button
            type="button"
            class="px-2 py-1 rounded-lg transition-colors flex items-center gap-1 shrink-0
                   {currentPath !== '/' ? 'text-sky-500 hover:bg-sky-500/10 font-medium' : 'text-(--rg-tx) font-bold'}"
            onclick={handleGoUp}
            disabled={currentPath === '/'}
            title="返回上一级"
          >
            <Icon icon="material-symbols:arrow-upward-rounded" width="15" />
            上一级
          </button>
          <span class="text-(--rg-mu2)">|</span>
          {#each breadcrumbs() as crumb, idx}
            {#if idx > 0}
              <Icon icon="material-symbols:chevron-right-rounded" width="14" class="text-(--rg-mu2) shrink-0" />
            {/if}
            <button
              type="button"
              class="px-2 py-0.5 rounded-md transition-colors shrink-0 truncate max-w-40
                     {crumb.path === currentPath
                       ? 'bg-sky-500/15 text-sky-500 font-bold'
                       : 'text-(--rg-tx2) hover:bg-(--rg-hover) hover:text-(--rg-tx)'}"
              onclick={() => loadDir(crumb.path)}
            >
              {crumb.name}
            </button>
          {/each}
        </div>

        <div class="flex items-center gap-2">
          <div class="relative flex-1">
            <span class="absolute left-3 top-1/2 -translate-y-1/2 text-(--rg-mu2)">
              <Icon icon="material-symbols:folder-outline-rounded" width="16" />
            </span>
            <input
              type="text"
              bind:value={customPath}
              placeholder="/nas/music 或 openlist:///nas/music"
              class="w-full h-9 pl-9 pr-3 rounded-xl border border-(--rg-bd) bg-(--rg-carte) text-xs font-mono text-(--rg-tx)
                     focus:outline-hidden focus:border-sky-500 focus:ring-1 focus:ring-sky-500/30 transition-all"
            />
          </div>
          <button
            type="button"
            class="h-9 px-3 rounded-xl cursor-pointer text-xs font-semibold shrink-0 transition-colors
                   bg-(--rg-s2) text-(--rg-tx2) hover:text-(--rg-tx) hover:bg-(--rg-hover) border border-(--rg-bd)"
            onclick={() => loadDir(customPath)}
            title="跳转到该路径"
          >
            转到
          </button>
        </div>
      </div>

      <!-- 目录浏览区域 -->
      <div class="flex-1 overflow-y-auto px-6 py-3 smart-scroll min-h-60 max-h-96">
        {#if loading}
          <div class="flex flex-col items-center justify-center py-16 text-(--rg-mu)">
            <Icon icon="lucide:loader-2" width="24" class="animate-spin mb-2 text-sky-500" />
            <p class="text-xs">正在连接 OpenList 并读取目录...</p>
          </div>
        {:else if errorMsg}
          <div class="flex flex-col items-center justify-center py-12 text-center rounded-2xl border border-dashed border-red-500/30 bg-red-500/5 p-4">
            <Icon icon="material-symbols:error-outline-rounded" width="32" class="text-red-500 mb-2" />
            <p class="text-sm font-semibold text-red-500">读取目录失败</p>
            <p class="text-xs text-(--rg-mu) mt-1 max-w-md break-all">{errorMsg}</p>
            <button
              type="button"
              class="mt-3 px-3 py-1.5 rounded-xl text-xs font-semibold bg-sky-500 text-white hover:bg-sky-600 transition"
              onclick={() => loadDir(currentPath)}
            >
              重试
            </button>
          </div>
        {:else if items.length === 0}
          <div class="flex flex-col items-center justify-center py-14 text-center rounded-2xl border border-dashed border-(--rg-bd2) bg-(--rg-creux)">
            <Icon icon="material-symbols:folder-open-outline-rounded" width="32" class="text-(--rg-mu2) mb-2" />
            <p class="text-sm font-semibold text-(--rg-tx2)">当前目录下无文件或文件夹</p>
            <p class="text-xs text-(--rg-mu) mt-0.5">您可以直接点击下方按钮将此路径添加为同步库</p>
          </div>
        {:else}
          <div class="grid grid-cols-1 gap-1">
            {#each items as item}
              <button
                type="button"
                class="w-full flex items-center gap-3 px-3 py-2 rounded-xl text-left transition-colors cursor-pointer
                       {item.is_dir ? 'hover:bg-sky-500/8 text-(--rg-tx)' : 'text-(--rg-mu) hover:bg-(--rg-s2)'}"
                onclick={() => {
                  if (item.is_dir) {
                    handleEnterDir(item);
                  } else {
                    const norm = currentPath === '/' ? `/${item.name}` : `${currentPath}/${item.name}`;
                    customPath = norm;
                  }
                }}
              >
                <span class="w-8 h-8 rounded-lg shrink-0 flex items-center justify-center {item.is_dir ? 'bg-sky-500/10 text-sky-500' : 'bg-(--rg-s2) text-(--rg-mu2)'}">
                  <Icon
                    icon={item.is_dir
                      ? 'material-symbols:folder-rounded'
                      : item.name.endsWith('.cue') || item.name.endsWith('.fpl')
                      ? 'material-symbols:album-outline-rounded'
                      : ['jpg', 'jpeg', 'png', 'webp'].some(ext => item.name.toLowerCase().endsWith(ext))
                      ? 'material-symbols:image-outline-rounded'
                      : 'material-symbols:music-note-rounded'}
                    width="18"
                  />
                </span>
                <div class="flex-1 min-w-0">
                  <div class="flex items-center gap-2">
                    <span class="text-xs font-semibold truncate {item.is_dir ? 'text-(--rg-tx)' : 'text-(--rg-tx2)'}">
                      {item.name}
                    </span>
                    {#if item.name.endsWith('.cue')}
                      <span class="px-1.5 py-0.2 rounded text-[10px] font-bold bg-amber-500/15 text-amber-500">CUE</span>
                    {:else if item.name.endsWith('.fpl')}
                      <span class="px-1.5 py-0.2 rounded text-[10px] font-bold bg-emerald-500/15 text-emerald-500">FPL</span>
                    {/if}
                  </div>
                  <span class="text-[10px] font-mono text-(--rg-mu2)">
                    {item.is_dir ? '文件夹' : `${(item.size / 1024 / 1024).toFixed(1)} MB`}
                    {#if item.modified} · {item.modified.slice(0, 10)}{/if}
                  </span>
                </div>
                {#if item.is_dir}
                  <Icon icon="material-symbols:chevron-right-rounded" width="16" class="text-(--rg-mu2) shrink-0" />
                {/if}
              </button>
            {/each}
          </div>
        {/if}
      </div>

      <!-- 底部操作栏 -->
      <div class="shrink-0 flex items-center justify-between gap-3 px-6 py-3.5 border-t border-(--rg-bd) bg-(--rg-creux)">
        <div class="flex items-center gap-2 text-xs text-(--rg-mu) min-w-0 flex-1">
          <span class="shrink-0 font-semibold text-(--rg-tx2)">将添加:</span>
          <span class="font-mono text-sky-500 truncate" title={customPath}>{customPath}</span>
        </div>

        <div class="flex items-center gap-2 shrink-0">
          <button
            type="button"
            class="h-10 px-4 rounded-xl cursor-pointer text-sm font-semibold transition-colors
                   text-(--rg-tx2) hover:bg-(--rg-hover) hover:text-(--rg-tx)"
            onclick={() => (open = false)}
            disabled={adding}
          >
            {$t("common.cancel")}
          </button>
          <button
            type="button"
            class="flex items-center gap-2 h-10 px-5 rounded-xl cursor-pointer text-sm font-bold transition
                   bg-sky-600 text-white hover:bg-sky-500 disabled:opacity-50 disabled:cursor-not-allowed shadow-sm"
            onclick={handleConfirmAdd}
            disabled={adding}
          >
            {#if adding}
              <Icon icon="lucide:loader-2" width="16" class="animate-spin" />
              正在添加...
            {:else}
              <Icon icon="material-symbols:check-rounded" width="18" />
              确定添加此文件夹
            {/if}
          </button>
        </div>
      </div>
    </div>
  </div>
</div>
