<script lang="ts">
  // 解码信息面板：快捷键呼出的覆盖层，显示音频格式、解码方式、输出设备与文件路径。
  import Icon from "@iconify/svelte";
  import { t, currentLocale } from "#lib/i18n";
  import { player } from "#lib/stores/player/player.store";
  import { volume } from "#lib/stores/player/volume.store";
  import { couleurMorceau } from "#lib/stores/player/trackColor.store";
  import { playbackPipelineStore, pipelineMode } from "#lib/stores/player/playbackPipeline.store";
  import { CHAINE, readableRate, fallbackMessage } from "#lib/helper/audio/audioChain";
  import { describeOutput } from "#lib/helper/audio/deviceLabel";
  import { isDsdFormat } from "#lib/helper/tools/audioFormatTools";
  import { closeDecodePanel } from "#lib/stores/ui/nowPlaying.store";

  const pipe = $derived($playbackPipelineStore);
  const audioFile = $derived($player?.audioFile);
  const path = $derived($player?.pathFile ?? "");

  const fmtRate = (hz?: number | null) => (hz ? readableRate(hz, $currentLocale) : "—");
  const chLabel = (n?: number | null) =>
    n === 1 ? $t("pipeline.channels_mono") : n === 2 ? $t("pipeline.channels_stereo") : n ? `${n} ch` : "—";
  const dsd = $derived(audioFile ? isDsdFormat(audioFile.audio_format) : false);

  const formatValue = $derived.by(() => {
    if (!audioFile) return "—";
    return [
      audioFile.audio_format?.toUpperCase(),
      dsd ? "1 bit" : audioFile.bits_per_sample ? `${audioFile.bits_per_sample} bit` : null,
      fmtRate(audioFile.sample_rate),
      chLabel(audioFile.channel),
    ].filter(Boolean).join(" · ");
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

  const outputValue = $derived(
    pipe
      ? [describeOutput({ name: pipe.device_name }).nom, fmtRate(pipe.output_sample_rate), chLabel(pipe.output_channels)]
          .filter(Boolean).join(" · ")
      : "—",
  );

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
    { icon: "material-symbols-light:tune-rounded", label: "decode.decoding", value: decodeValue, mono: true },
    { icon: "material-symbols-light:speaker-outline-rounded", label: "decode.output_device", value: outputValue, mono: false },
    { icon: "material-symbols-light:memory-rounded", label: "decode.backend", value: pipe?.backend ?? "—", mono: true },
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
          <dt class="text-[10.5px] font-bold uppercase tracking-[0.07em] text-(--lc-mu)">{$t("decode.path")}</dt>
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
