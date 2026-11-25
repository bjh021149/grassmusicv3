import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { get } from "svelte/store";

import { player } from "#lib/stores/player/player.store";
import { queueState } from "#lib/stores/queue/queueState.store";
import { settingsStore } from "#lib/stores/settings/settings.store";
import { runPlayerCommand } from "#lib/services/player/playerCommand";

// ============================================================================
// SERVICE FRONTEND POUR SMTC (System Media Transport Controls)
//
// Côté backend, `souvlaki` parle aux 3 OS (Windows SMTC, macOS Now Playing,
// Linux MPRIS). Ici on fait juste la plomberie :
//   1. Push les métadonnées du morceau courant chaque fois qu'il change
//   2. Push l'état de lecture (playing / paused / stopped) au fil du status
//   3. Écoute les events "smtc-command" émis par le Rust quand l'OS demande
//      play/pause/next/prev (touches média clavier, mini-player Windows, etc.)
//
// L'enable/disable est piloté par le réglage `system_media_controls`. Quand
// désactivé, on coupe complètement l'intégration côté Rust (rien n'apparaît
// dans l'OS) → utile sur Linux sans D-Bus ou Windows N.
// ============================================================================

let unsubPlayer: (() => void) | null = null;
let unlistenCommand: UnlistenFn | null = null;
let enabled = false;

/** Dernier trackId pushé en métadonnées — évite de re-pousser pour rien. */
let lastTrackId: string | null = null;
/** Dernier statut pushé — anti-spam. */
let lastStatus = "";
/** Dernière position rapportée à l'OS — pour détecter les seeks et cadencer les updates. */
let lastReportedPosition = -1;
let lastPeriodicPushTime = 0;
let lastPushedDuration = 0;
let lastPushedCover: string | undefined = undefined;
let lastPushedAlbum: string | undefined = undefined;
let lastPushedTitle = "";
let lastPushedArtist: string | undefined = undefined;

function pushCurrentMetadata() {
  const qs = get(queueState);
  const p = get(player);
  const idx = qs.currentIndex;
  const track = idx >= 0 ? qs.tracks[idx] : null;

  const title = track?.title || p.audioFile?.tags?.title || "GrassMusic";
  const artist = track?.artist || p.audioFile?.tags?.artist || undefined;
  const album = p.audioFile?.tags?.album || (track as any)?.album || undefined;

  let duration: number | undefined = undefined;
  if (p.duration && p.duration > 0 && Number.isFinite(p.duration)) {
    duration = p.duration;
  } else if (track?.duration && track.duration > 0 && Number.isFinite(track.duration)) {
    duration = track.duration;
  } else if (p.audioFile?.duration && p.audioFile.duration > 0 && Number.isFinite(p.audioFile.duration)) {
    duration = p.audioFile.duration;
  }

  let coverPath: string | undefined = undefined;
  if (track?.cover && track.cover !== "/images/no-cd.png") {
    coverPath = track.cover;
  } else if (p.audioFile?.tags?.attached_images?.[0]?.image_src) {
    coverPath = p.audioFile.tags.attached_images[0].image_src;
  }

  lastPushedTitle = title;
  lastPushedArtist = artist;
  lastPushedAlbum = album;
  lastPushedDuration = duration ?? 0;
  lastPushedCover = coverPath;

  invoke("update_media_metadata", {
    payload: {
      title,
      artist,
      album,
      cover_path: coverPath,
      duration_secs: duration,
    },
  }).catch((e) => console.warn("[smtc] metadata push failed:", e));
}

function pushPlaybackState(status: string, positionSecs: number | undefined) {
  let state: "playing" | "paused" | "stopped";
  if (status === "playing") state = "playing";
  else if (status === "paused") state = "paused";
  else state = "stopped"; // idle, ready, ended → stopped pour l'OS

  const safePos =
    positionSecs !== undefined && Number.isFinite(positionSecs) && positionSecs >= 0
      ? positionSecs
      : (state === "playing" || state === "paused" ? 0 : undefined);

  lastStatus = status;
  if (safePos !== undefined) {
    lastReportedPosition = safePos;
  }
  lastPeriodicPushTime = Date.now();

  invoke("update_media_playback", {
    payload: {
      state,
      position_secs: safePos,
    },
  }).catch((e) => console.warn("[smtc] playback push failed:", e));
}

async function attachListeners() {
  // Listener Tauri : commandes OS → playerService
  // "quit" / "raise" sont ignorés : on ne ferme ni ne ramène l'appli depuis SMTC.
  unlistenCommand = await listen<string>("smtc-command", (event) => runPlayerCommand(event.payload));

  // Abonnement player store : track change → metadata, status change → state
  unsubPlayer = player.subscribe((p) => {
    if (!enabled) return;

    const currentPos =
      p.jsPosition !== undefined && Number.isFinite(p.jsPosition) && p.jsPosition >= 0
        ? p.jsPosition
        : (p.rustPosition ?? 0);

    // 1. Changement de morceau
    if (p.trackId && p.trackId !== lastTrackId) {
      lastTrackId = p.trackId;
      lastReportedPosition = -1;
      pushCurrentMetadata();
      pushPlaybackState(p.status, currentPos);
      return;
    }

    // 2. Raffinement des métadonnées (durée, album, ou image intégrée chargée après l'ouverture)
    if (p.trackId && p.trackId === lastTrackId) {
      const qs = get(queueState);
      const track = qs.currentIndex >= 0 ? qs.tracks[qs.currentIndex] : null;
      const dur = p.duration > 0 ? p.duration : (p.audioFile?.duration ?? 0);
      const album = p.audioFile?.tags?.album || (track as any)?.album;
      const tagCover = (track?.cover && track.cover !== "/images/no-cd.png" ? track.cover : undefined)
        || p.audioFile?.tags?.attached_images?.[0]?.image_src;

      const durChanged = dur > 0 && Math.abs(dur - lastPushedDuration) > 0.5;
      const albumChanged = album && album !== lastPushedAlbum;
      const coverChanged = tagCover && tagCover !== lastPushedCover;

      if (durChanged || albumChanged || coverChanged) {
        pushCurrentMetadata();
      }
    }

    // 3. Changement d'état (play / pause / stop)
    if (p.status !== lastStatus) {
      pushPlaybackState(p.status, currentPos);
      return;
    }

    // 4. Synchronisation continue de la progression pendant la lecture (seek & périodique)
    if (p.status === "playing") {
      const now = Date.now();
      const seekDiscontinuity = Math.abs(currentPos - lastReportedPosition) > 1.8;
      const periodicInterval = now - lastPeriodicPushTime >= 2000;

      if (seekDiscontinuity || periodicInterval) {
        pushPlaybackState(p.status, currentPos);
      }
    }
  });
}

function detachListeners() {
  if (unlistenCommand) {
    unlistenCommand();
    unlistenCommand = null;
  }
  if (unsubPlayer) {
    unsubPlayer();
    unsubPlayer = null;
  }
  lastTrackId = null;
  lastStatus = "";
  lastReportedPosition = -1;
  lastPeriodicPushTime = 0;
  lastPushedDuration = 0;
  lastPushedCover = undefined;
  lastPushedAlbum = undefined;
  lastPushedTitle = "";
  lastPushedArtist = undefined;
}

export const mediaControlsService = {
  /**
   * Active SMTC côté backend + branche les listeners frontend.
   * Idempotent.
   */
  async enable() {
    if (enabled) return;
    try {
      await invoke("enable_media_controls");
    } catch (e) {
      console.warn("[smtc] enable failed:", e);
      return;
    }
    enabled = true;
    await attachListeners();

    // Si un morceau est déjà chargé au moment de l'activation, on pousse
    // tout de suite pour ne pas attendre le prochain changement.
    const p = get(player);
    if (p.trackId) {
      lastTrackId = p.trackId;
      lastStatus = p.status;
      pushCurrentMetadata();
      pushPlaybackState(p.status, p.jsPosition);
    }
  },

  /** Désactive SMTC + détache les listeners. Idempotent. */
  async disable() {
    if (!enabled) return;
    enabled = false;
    detachListeners();
    try {
      await invoke("disable_media_controls");
    } catch (e) {
      console.warn("[smtc] disable failed:", e);
    }
  },

  /**
   * Synchronise l'état runtime avec le réglage utilisateur.
   * À appeler au démarrage et après chaque toggle dans les réglages.
   */
  async sync() {
    const wanted = settingsStore.get("system_media_controls") === "true";
    if (wanted && !enabled) {
      await this.enable();
    } else if (!wanted && enabled) {
      await this.disable();
    }
  },

  isEnabled() {
    return enabled;
  },
};
