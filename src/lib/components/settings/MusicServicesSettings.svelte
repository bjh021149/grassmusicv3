<script lang="ts">
  // 音乐服务配置：Netease API / AList (OpenList) / metamanager (17800)。
  // 与 `musicapi.config.json` 同一份数据；保存走后端命令并热重建客户端，
  // 不需要重启应用。密钥只回传掩码，留空即「不改动」。
  import Icon from "@iconify/svelte";
  import { onMount } from "svelte";
  import { invoke } from "@tauri-apps/api/core";
  import { t } from "#lib/i18n";
  import { toasts } from "#lib/stores/ui/toast.store";
  import { syncNeteaseProfileIfDefault } from "#lib/services/profil/neteaseProfileSync";
  import OptionGroup from "#lib/components/ui/input/OptionGroup.svelte";
  import OptionItem from "#lib/components/ui/input/OptionItem.svelte";
  import OptionBlock from "#lib/components/ui/input/OptionBlock.svelte";
  import FormInput from "#lib/components/ui/input/FormInput.svelte";
  import GhostButton from "#lib/components/ui/button/GhostButton.svelte";
  import Badge from "#lib/components/ui/text/Badge.svelte";

  type ServiceConfig = {
    netease: { base_url: string; cookie_set: boolean; cookie_masked: string };
    alist: { base_url: string; username: string; password_set: boolean; password_masked: string };
    metadata: { base_url: string };
    music_root_path: string;
    config_path: string;
    env_overrides: string[];
  };

  let config = $state<ServiceConfig | null>(null);
  let loading = $state(false);
  let saving = $state(false);
  let checking = $state(false);
  let health = $state<Record<string, boolean> | null>(null);

  // 表单值单独存：秘密字段留空 = 保持原值，绝不把掩码写回磁盘。
  let neteaseUrl = $state("");
  let cookie = $state("");
  let alistUrl = $state("");
  let alistUser = $state("");
  let alistPass = $state("");
  let metaUrl = $state("");
  let rootPath = $state("");

  function fill(c: ServiceConfig) {
    config = c;
    neteaseUrl = c.netease.base_url;
    cookie = "";
    alistUrl = c.alist.base_url;
    alistUser = c.alist.username;
    alistPass = "";
    metaUrl = c.metadata.base_url;
    rootPath = c.music_root_path;
  }

  async function load() {
    loading = true;
    try {
      fill(await invoke<ServiceConfig>("musicapi_get_config"));
    } catch (e) {
      toasts.push({ type: "error", title: $t("music_services.title"), message: String(e) });
    } finally {
      loading = false;
    }
  }

  async function check() {
    checking = true;
    try {
      health = await invoke<Record<string, boolean>>("music_status");
    } catch (e) {
      health = null;
      toasts.push({ type: "error", title: $t("music_services.check"), message: String(e) });
    } finally {
      checking = false;
    }
  }

  async function save() {
    saving = true;
    try {
      const payload = {
        netease: {
          base_url: neteaseUrl.trim(),
          // 空字符串会被后端当作「清除」；只有用户真的输入了才发送。
          ...(cookie.trim() ? { cookie: cookie.trim() } : {}),
        },
        alist: {
          base_url: alistUrl.trim(),
          username: alistUser.trim(),
          ...(alistPass.trim() ? { password: alistPass.trim() } : {}),
        },
        metadata: { base_url: metaUrl.trim() },
        music_root_path: rootPath.trim(),
      };
      fill(await invoke<ServiceConfig>("musicapi_update_config", { payload }));
      toasts.push({ type: "success", title: $t("music_services.title"), message: $t("music_services.saved") });
      health = null;
      // 刚接入网易：若档案仍是默认值，直接用登录账号的昵称/头像。
      // 不阻塞保存；未登录或取不到资料会静默跳过。
      void syncNeteaseProfileIfDefault();
    } catch (e) {
      toasts.push({ type: "error", title: $t("music_services.title"), message: String(e) });
    } finally {
      saving = false;
    }
  }

  onMount(() => { void load(); });

  const envLabel = (key: string) => key;
</script>

<OptionGroup
  foldKey="settings.music_services"
  title={$t("music_services.title")}
  hint={$t("music_services.hint")}
>
  {#snippet action()}
    <Badge tone="amber">NETEASE · AList · metamanager</Badge>
  {/snippet}

  <OptionBlock keywords="netease alist openlist metamanager 音乐 服务 配置 api cookie 密码">
    <div class="flex flex-col gap-4 px-5 py-5">
      <p class="text-[13px] text-(--rg-mu) text-pretty">{$t("music_services.desc")}</p>

      {#if config?.env_overrides.length}
        <div class="flex items-start gap-2.5 rounded-xl border border-(--rg-bd) bg-(--rg-s2) px-3.5 py-3">
          <Icon icon="material-symbols:info-outline" width="18" class="shrink-0 mt-px text-(--rg-am)" />
          <p class="text-[12.5px] text-(--rg-mu) text-pretty">
            {$t("music_services.env_note")}: <code class="font-mono">{config.env_overrides.map(envLabel).join(", ")}</code>
          </p>
        </div>
      {/if}

      <div class="grid grid-cols-1 md:grid-cols-2 gap-x-5 gap-y-4">
        <div class="flex flex-col gap-1.5">
          <label class="text-[12px] font-semibold text-(--rg-tx2)" for="ms-netease-url">{$t("music_services.netease_url")}</label>
          <FormInput id="ms-netease-url" bind:value={neteaseUrl} mono placeholder="http://192.168.1.128:3000" />
        </div>
        <div class="flex flex-col gap-1.5">
          <label class="text-[12px] font-semibold text-(--rg-tx2)" for="ms-cookie">
            {$t("music_services.cookie")}
            {#if config?.netease.cookie_set}
              <span class="font-normal text-(--rg-mu)">({config.netease.cookie_masked})</span>
            {/if}
          </label>
          <FormInput id="ms-cookie" bind:value={cookie} password placeholder={$t("music_services.keep_hint")} />
        </div>
        <div class="flex flex-col gap-1.5">
          <label class="text-[12px] font-semibold text-(--rg-tx2)" for="ms-alist-url">{$t("music_services.alist_url")}</label>
          <FormInput id="ms-alist-url" bind:value={alistUrl} mono placeholder="http://192.168.1.128:5244" />
        </div>
        <div class="flex flex-col gap-1.5">
          <label class="text-[12px] font-semibold text-(--rg-tx2)" for="ms-alist-user">{$t("music_services.alist_user")}</label>
          <FormInput id="ms-alist-user" bind:value={alistUser} />
        </div>
        <div class="flex flex-col gap-1.5">
          <label class="text-[12px] font-semibold text-(--rg-tx2)" for="ms-alist-pass">
            {$t("music_services.alist_pass")}
            {#if config?.alist.password_set}
              <span class="font-normal text-(--rg-mu)">({config.alist.password_masked})</span>
            {/if}
          </label>
          <FormInput id="ms-alist-pass" bind:value={alistPass} password placeholder={$t("music_services.keep_hint")} />
        </div>
        <div class="flex flex-col gap-1.5">
          <label class="text-[12px] font-semibold text-(--rg-tx2)" for="ms-meta-url">{$t("music_services.meta_url")}</label>
          <FormInput id="ms-meta-url" bind:value={metaUrl} mono placeholder="http://127.0.0.1:17800" />
        </div>
        <div class="flex flex-col gap-1.5 md:col-span-2">
          <label class="text-[12px] font-semibold text-(--rg-tx2)" for="ms-root">{$t("music_services.root")}</label>
          <FormInput id="ms-root" bind:value={rootPath} mono placeholder="/nas/音乐" />
          <p class="text-[12px] text-(--rg-mu2)">{$t("music_services.root_hint")}</p>
        </div>
      </div>

      {#if config}
        <p class="font-mono text-[11.5px] text-(--rg-mu2) truncate" title={config.config_path}>
          {$t("music_services.config_path")}: {config.config_path}
        </p>
      {/if}

      {#if health}
        <div class="flex flex-wrap gap-2 text-[12px]">
          {#each [["netease", "Netease"], ["alist", "AList"], ["metadata", "metamanager"]] as [key, label]}
            <Badge tone={health[key] ? "green" : "amber"}>{label}: {health[key] ? $t("music_services.ok") : $t("music_services.fail")}</Badge>
          {/each}
        </div>
      {/if}

      <div class="flex flex-wrap items-center gap-2">
        <GhostButton icon="material-symbols:save-outline-rounded" label={$t("music_services.save")} busy={saving} disabled={loading || !config} onclick={() => void save()} />
        <GhostButton icon="material-symbols:network-check-rounded" label={$t("music_services.check")} busy={checking} disabled={loading} onclick={() => void check()} />
      </div>
    </div>
  </OptionBlock>
</OptionGroup>
