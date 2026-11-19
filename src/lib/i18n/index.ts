import { derived } from "svelte/store";
import { settingsStore } from "#lib/stores/settings/settings.store";

import fr from "./locales/fr.json";
import en from "./locales/en.json";
import es from "./locales/es.json";
import de from "./locales/de.json";
import it from "./locales/it.json";
import zh from "./locales/zh.json";

type Translations = Record<string, any>;

// 递归合并：以英文为底，用目标语言覆盖已翻译的键。
// 未翻译的键回退英文，避免界面出现裸 key（如 "settings.xxx"）。
function mergeWithFallback(base: Translations, patch: Translations): Translations {
  const out: Translations = { ...base };
  for (const [k, v] of Object.entries(patch)) {
    if (
      v && typeof v === "object" && !Array.isArray(v) &&
      out[k] && typeof out[k] === "object" && !Array.isArray(out[k])
    ) {
      out[k] = mergeWithFallback(out[k], v);
    } else {
      out[k] = v;
    }
  }
  return out;
}

const zhFull = mergeWithFallback(en, zh);

// 所有语言都以英文为兜底：新增的键在尚未翻译的语言里回退英文，绝不显示裸 key。
const locales: Record<string, Translations> = {
  fr: mergeWithFallback(en, fr),
  en,
  es: mergeWithFallback(en, es),
  de: mergeWithFallback(en, de),
  it: mergeWithFallback(en, it),
  zh: zhFull,
};

// Store réactif de la langue courante — dérivé du settings store
const currentLocale = derived(settingsStore, ($settings) => {
  return $settings.language || 'fr';
});

// Store des traductions courantes
const translations = derived(currentLocale, ($locale) => {
  return locales[$locale] || locales['fr'];
});

/**
 * Store réactif de traduction
 * Usage dans les templates : {$t('home.greeting_morning')}
 * Se met à jour automatiquement quand la langue change
 */
export const t = derived(translations, ($trans) => {
  return (key: string): string => {
    const keys = key.split('.');

    let result: any = $trans;
    for (const k of keys) {
      if (result && typeof result === 'object' && k in result) {
        result = result[k];
      } else {
        return key;
      }
    }

    return typeof result === 'string' ? result : key;
  };
});

export { currentLocale, translations };
