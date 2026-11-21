<script lang="ts">
import { goto } from "$app/navigation";
import { page } from "$app/state";
import LibraryImportingLoader from "#lib/components/library/common/loader/LibraryImportingLoader.svelte";
import { importAffiche } from "#lib/stores/library/importProgress.store";
import { onMount } from "svelte";
import { lastSection } from "#lib/config/libraryTabs";

const libraryId = $derived(Number(page.params.library_id));

// Simple étape : on file vers la dernière vue visitée (morceaux/artistes/albums/genres).
onMount(() => goto(`/library/${libraryId}/${lastSection(libraryId)}`, { replace: true }));
</script>

{#if $importAffiche}
  <LibraryImportingLoader />
{/if}
