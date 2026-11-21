// Liens de soutien du projet : section « Soutenir » d'À propos et message après une mise à jour.
// Renseigner vos propres liens ici lorsqu'ils existeront ; tant qu'ils sont vides, les
// boutons correspondants restent affichés mais ne pointent nulle part.
export const SUPPORT_LINKS = {
  patreon: "",
  kofi: "",
  paypal: "",
  github: "",
} as const;

/** Section « Soutenir » du site, dans la langue de l'appli (objectif de dons et moyens de soutien). */
export function supportPageUrl(locale: string): string {
  void locale;
  return "";
}
