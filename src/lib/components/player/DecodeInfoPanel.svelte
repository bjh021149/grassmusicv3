<script lang="ts">
  // 解码信息面板：快捷键（或底部「解码信息」）呼出的覆盖层。
  // 音频格式与码率、解码方式、输出设备与后端、来源、文件路径/流地址都在这里。
  import Icon from "@iconify/svelte";
  import { t, currentLocale } from "#lib/i18n";
  import { player } from "#lib/stores/player/player.store";
  import { volume } from "#lib/stores/player/volume.store";
  import { couleurMorceau } from "#lib/stores/player/trackColor.store";
  import { playbackPipelineStore, pipelineMode } from "#lib/stores/player/playbackPipeline.store";
  import { CHAINE, readableRate, fallbackMessage } from "#lib/helper/audio/audioChain";
  import { describeOutput } from "#lib/helper/audio/deviceLabel";
  import { isDsdFormat, formatBitrate } from "#lib/helper/tools/audioFormatTools";
  import { radioPlayer } from "#lib/stores/radio/radioPlayer.store";
  import { serverStore } from "#lib/stores/mediaServer/mediaServer.store";
  import { libraryStore } from "#lib/stores/library/library.store";
  import { remoteServerId } from "#lib/types/db/library/Library";
  import { closeDecodePanel } from "#lib/stores/ui/nowPlaying.store";

  const pipe = $derived($playbackPipelineStore);
  const audioFile = $derived($player?.audioFile);
  // Radio : le flux n'a pas de fichier ; format, débit et adresse viennent de la station.
  const station = $derived($radioPlayer.station);
  const path = $derived(station ? (station.stream_url ?? "") : ($player?.pathFile ?? ""));

  const fmtRate = (hz?: number | null) => (hz ? readableRate(hz, $currentLocale) : "—");
  // 声道未知时返回空串：由 join 丢掉，避免出现「· —」这种残段。
  const chLabel = (n?: number | null) =>
    n === 1 ? $t("pipeline.channels_mono") : n === 2 ? $t("pipeline.channels_stereo") : n ? `${n} ch` : "";
  const dsd = $derived(audioFile ? isDsdFormat(audioFile.audio_format) : false);

  const formatValue = $derived.by(() => {
    if (station) return station.codec?.toUpperCase() ?? "—";
    if (!audioFile) return "—";
    return [
      audioFile.audio_format?.toUpperCase(),
      dsd ? "1 bit" : audioFile.bits_per_sample ? `${audioFile.bits_per_sample} bit` : null,
      audioFile.sample_rate ? fmtRate(audioFile.sample_rate) : null,
      chLabel(audioFile.channel),
    ].filter(Boolean).join(" · ") || "—";
  });

  // Débit et poids du fichier : la ligne d'état les portait avant d'être repliée ici.
  const qualityValue = $derived.by(() => {
    if (station) {
      return [
        $radioPlayer.bitrate ? `${$radioPlayer.bitrate} kbit/s` : null,
        station.reduced_quality ? $t("radios.reduced_short") : null,
      ].filter(Boolean).join(" · ") || "—";
    }
    if (!audioFile) return "—";
    return [
      audioFile.bitrate ? formatBitrate(audioFile.bitrate) : null,
      audioFile.file_size ? $t("player.size_mb").replace("{n}", String(Math.round(audioFile.file_size / 1024 / 1024))) : null,
    ].filter(Boolean).join(" · ") || "—";
  });

  /** D'où vient le son : station, serveur média (avec son état), ou fichier local. */
  const sourceValue = $derived.by(() => {
    if (station) return station.name ?? $t("decode.source_radio");
    const id = remoteServerId($player?.pathFile);
    if (id == null) return $t("decode.source_local");
    const nom =
      $serverStore.servers.find((s) => s.id === id)?.name ??
      $libraryStore.libraries.find((l) => l.server_id === id)?.server_name ??
      "";
    const enLigne = $serverStore.online[id];
    return [nom, enLigne === undefined ? null : enLigne ? $t("decode.source_online") : $t("decode.source_offline")]
      .filter(Boolean).join(" · ");
  });

  const decodeValue = $derived.by(() => {
    if (!pipe) return "—";
    if (pipe.intermediate_pcm_rate != null) {
      const taps = pipe.dsd_filter_taps ? ` · taps ${pipe.dsd_filter_taps}` : "";
      return `DSD → PCM ${fmtRate(pipe.intermediate_pcm_rate)}${taps}`;
    }
    if ((pipe.backend ?? "").endsWith("DoP")) return `DoP ${fmtRate(pipe.output_sample_rate)}`;
    if (pipe.resampler_active) {
      return `${fmtRate(pipe.intermediate_pcm_rate ?? audioFile?.sample_rate)} → ${fmtRate(pipe.output_sample_rate)}`;
    }
    return $t("decode.passthrough");
  });

  const outputValue = $derived.by(() => {
    if (!pipe) return "—";
    return [
      describeOutput({ name: pipe.device_name }).nom,
      pipe.output_sample_rate ? fmtRate(pipe.output_sample_rate) : null,
      chLabel(pipe.output_channels),
    ].filter(Boolean).join(" · ") || "—";
  });

  const etat = $derived(pipe ? pipelineMode(pipe, $volume) : null);
  const etatInfo = $derived(etat ? CHAINE[etat] : null);
  const repli = $derived(pipe ? fallbackMessage(pipe, $t, (hz) => readableRate(hz, $currentLocale)) : null);

  let copie = $state(false);
  async function copyPath() {
    if (!path) return;
    try {
      await navigator.clipboard.writeText(path);
      copie = true;
      setTimeout(() => (copie = false), 1500);
    } catch (e) {
      console.error("[decode] clipboard failed:", e);
    }
  }

  const rows = $derived([
    { icon: "material-symbols-light:audio-file-outline-rounded", label: "decode.format", value: formatValue, mono: true },
    { icon: "material-symbols-light:speed-rounded", label: "decode.quality", value: qualityValue, mono: true },
    { icon: "material-symbols-light:tune-rounded", label: "decode.decoding", value: decodeValue, mono: true },
    { icon: "material-symbols-light:speaker-outline-rounded", label: "decode.output_device", value: outputValue, mono: false },
    { icon: "material-symbols-light:memory-rounded", label: "decode.backend", value: pipe?.backend ?? "—", mono: true },
    { icon: "material-symbols-light:cloud-outline-rounded", label: "decode.source", value: sourceValue, mono: false },
  ]);
</script>

<div class="fixed inset-0 z-[110] flex items-center justify-center p-6">
  <button
    type="button"
    class="absolute inset-0 bg-black/45 backdrop-blur-sm cursor-default"
    aria-label={$t("common.close")}
    onclick={closeDecodePanel}
  ></button>
  <div
    class="lecteur relative w-full max-w-[36rem] rounded-2xl border p-5 bg-(--lc-menu) border-(--lc-menu-bd) text-(--lc-tx) shadow-[0_24px_60px_rgba(0,0,0,0.45)]"
    style:--lh={$couleurMorceau.h}
    style:--ls={$couleurMorceau.s}
    role="dialog"
    aria-modal="true"
    aria-label={$t("decode.title")}
  >
    <div class="flex items-center gap-2.5 pb-3">
      <span class="text-[11px] font-bold uppercase tracking-[0.14em] text-(--lc-mu)">{$t("decode.title")}</span>
      {#if etatInfo}
        <span class="h-5.5 px-2 flex items-center gap-1.5 rounded-full border text-[10.5px] font-semibold whitespace-nowrap {etatInfo.teinte}">
          <span class="w-1.5 h-1.5 rounded-full bg-current"></span>{$t(etatInfo.cle)}
        </span>
      {/if}
      <button type="button" class="ml-auto w-8 h-8 flex items-center justify-center rounded-lg cursor-pointer text-(--lc-mu) hover:text-(--lc-ic-fort) hover:bg-(--lc-survol)"
              title={$t("common.close")} aria-label={$t("common.close")} onclick={closeDecodePanel}>
        <Icon icon="lucide:x" width="18" />
      </button>
    </div>

    {#if repli}
      <p class="mb-3 flex gap-2 px-3 py-2 rounded-[10px] text-[11.5px] leading-snug bg-amber-500/12 text-amber-800 dark:text-amber-200">
        <Icon icon="material-symbols:warning-outline-rounded" width="15" class="shrink-0 mt-px text-amber-600 dark:text-amber-400" />{repli}
      </p>
    {/if}

    <dl class="divide-y divide-(--lc-trait)">
      {#each rows as r (r.label)}
        <div class="flex items-start gap-3 py-2.5">
          <span class="shrink-0 w-6.5 h-6.5 rounded-lg flex items-center justify-center bg-(--lc-survol) text-(--lc-tx2)">
            <Icon icon={r.icon} width="16" />
          </span>
          <div class="min-w-0 flex-1">
            <dt class="text-[10.5px] font-bold uppercase tracking-[0.07em] text-(--lc-mu)">{$t(r.label)}</dt>
            <dd class="text-[13px] font-semibold break-words {r.mono ? 'font-mono text-[12.5px] font-medium' : ''}" title={r.value}>{r.value}</dd>
          </div>
        </div>
      {/each}

      <div class="flex items-start gap-3 py-2.5">
        <span class="shrink-0 w-6.5 h-6.5 rounded-lg flex items-center justify-center bg-(--lc-survol) text-(--lc-tx2)">
          <Icon icon="material-symbols-light:folder-open-outline-rounded" width="16" />
        </span>
        <div class="min-w-0 flex-1">
          <dt class="text-[10.5px] font-bold uppercase tracking-[0.07em] text-(--lc-mu)">{$t(station ? "decode.stream_url" : "decode.path")}</dt>
          <dd class="flex items-center gap-2 min-w-0">
            <span class="min-w-0 flex-1 truncate font-mono text-[11.5px] text-(--lc-tx2)" title={path || $t("decode.no_track")}>
              {path || $t("decode.no_track")}
            </span>
            {#if path}
              <button type="button" class="shrink-0 w-7 h-7 flex items-center justify-center rounded-md cursor-pointer text-(--lc-mu) hover:text-(--lc-ic-fort) hover:bg-(--lc-survol)"
                      title={copie ? $t("decode.copied") : $t("decode.copy")} aria-label={$t("decode.copy")} onclick={copyPath}>
                <Icon icon={copie ? "material-symbols-light:check-rounded" : "material-symbols-light:content-copy-outline-rounded"} width="15" />
              </button>
            {/if}
          </dd>
        </div>
      </div>
    </dl>

    <p class="pt-2.5 mt-1 border-t border-(--lc-trait) text-[10.5px] text-(--lc-mu)">
      {$t("decode.hint")}
    </p>
  </div>
</div>
