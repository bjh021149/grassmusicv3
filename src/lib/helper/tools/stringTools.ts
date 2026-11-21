

/**
 * Decode the last segment of a `netease://<id>/<encoded title>` logical path.
 * Online tracks carry their title percent-encoded in the path (`encodeURIComponent`
 * in neteasePlay.songPath); tracks not yet cached in the local library have no
 * `library_cache` row, so this is the only source for their display title.
 * Returns null for ordinary file paths, which must never be decoded (a literal
 * `%20` in a filename is meaningful and not an escape).
 */
function decodeNeteaseSegment(last: string, path: string): string | null {
  if (!path.startsWith("netease://")) return null;
  try {
    return decodeURIComponent(last);
  } catch {
    // Malformed escape: keep the raw segment rather than crash the whole list.
    return last;
  }
}

/**
 * Filename (basename) of a path, without the extension.
 *   /a/b/A5.Remedy.dff  →  "A5.Remedy"
 *   C:\\Music\\song.flac →  "song"
 *   netease://42/%E4%B8%89%E7%80%81  →  "三瀁"   (title decoded, no extension to strip)
 *
 * Returns an empty string if the path is empty.
 */
function fileStem(path: string | null | undefined): string {
  if (!path) return "";
  const normalized = path.replace(/\\/g, "/");
  const last = normalized.split("/").pop() ?? "";
  // Logical path: the last segment IS the (encoded) title, not a filename with
  // an extension — decode it and return as-is (a dot in the title is not an ext).
  const decoded = decodeNeteaseSegment(last, path);
  if (decoded !== null) return decoded;
  const dot = last.lastIndexOf(".");
  return dot > 0 ? last.slice(0, dot) : last;
}

/**
 * Best-effort display title for a track.
 *   - tag title if present (e.g. "Crazy In Love")
 *   - fallback to the filename without extension when the tag is missing
 *     (typical of DSF/DFF files that don't embed an ID3 chunk)
 *   - finally falls back to the provided `unknownLabel` (i18n)
 */
function displayTitle(
  title: string | null | undefined,
  path: string | null | undefined,
  unknownLabel: string,
): string {
  const t = title?.trim();
  if (t) return t;
  const stem = fileStem(path);
  if (stem) return stem;
  return unknownLabel;
}

/** « Dido; Dido » → « Dido » : les tags multiples, dédoublonnés et joints. */
function readableArtists(valeur: string | null | undefined): string | null {
  const noms = [...new Set((valeur ?? "").split(";").map((n) => n.trim()).filter(Boolean))];
  return noms.length > 0 ? noms.join(", ") : null;
}

export { fileStem, displayTitle, readableArtists };