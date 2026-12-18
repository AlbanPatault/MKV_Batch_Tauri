<script lang="ts">
  // Small flag for a language code. Windows shows no emoji flags, so they are drawn here (simplified).
  // Languages without a clear country show their code instead.
  let { lang }: { lang: string } = $props();

  const COUNTRY: Record<string, string> = {
    fr: "FR", "fr-FR": "FR", "fr-CA": "CA", en: "GB", "en-GB": "GB", "en-US": "US", es: "ES", "es-ES": "ES",
    "es-419": "MX", de: "DE", it: "IT", pt: "PT", "pt-BR": "BR", nl: "NL", ja: "JP", ko: "KR", zh: "CN", ru: "RU", pl: "PL",
  };
  let country = $derived(COUNTRY[lang] ?? COUNTRY[lang.split("-")[0]] ?? "");
  let code = $derived(lang === "und" ? "" : lang.split("-")[0].toUpperCase());
</script>

{#if country}
  <svg class="flag" viewBox="0 0 30 20" aria-hidden="true">
    {#if country === "FR"}
      <rect width="10" height="20" fill="#0055A4" /><rect x="10" width="10" height="20" fill="#fff" /><rect x="20" width="10" height="20" fill="#EF4135" />
    {:else if country === "IT"}
      <rect width="10" height="20" fill="#009246" /><rect x="10" width="10" height="20" fill="#fff" /><rect x="20" width="10" height="20" fill="#CE2B37" />
    {:else if country === "MX"}
      <rect width="10" height="20" fill="#006847" /><rect x="10" width="10" height="20" fill="#fff" /><rect x="20" width="10" height="20" fill="#CE1126" /><circle cx="15" cy="10" r="2.4" fill="#8C6A2E" />
    {:else if country === "DE"}
      <rect width="30" height="7" fill="#000" /><rect y="6.67" width="30" height="7" fill="#DD0000" /><rect y="13.33" width="30" height="6.67" fill="#FFCE00" />
    {:else if country === "NL"}
      <rect width="30" height="7" fill="#AE1C28" /><rect y="6.67" width="30" height="7" fill="#fff" /><rect y="13.33" width="30" height="6.67" fill="#21468B" />
    {:else if country === "RU"}
      <rect width="30" height="7" fill="#fff" /><rect y="6.67" width="30" height="7" fill="#0039A6" /><rect y="13.33" width="30" height="6.67" fill="#D52B1E" />
    {:else if country === "PL"}
      <rect width="30" height="10" fill="#fff" /><rect y="10" width="30" height="10" fill="#DC143C" />
    {:else if country === "ES"}
      <rect width="30" height="20" fill="#AA151B" /><rect y="5" width="30" height="10" fill="#F1BF00" />
    {:else if country === "PT"}
      <rect width="30" height="20" fill="#FF0000" /><rect width="12" height="20" fill="#006600" /><circle cx="12" cy="10" r="3.6" fill="#FFE000" />
    {:else if country === "GB"}
      <rect width="30" height="20" fill="#012169" />
      <path d="M0 0L30 20M30 0L0 20" stroke="#fff" stroke-width="4" />
      <path d="M0 0L30 20M30 0L0 20" stroke="#C8102E" stroke-width="1.4" />
      <path d="M15 0V20M0 10H30" stroke="#fff" stroke-width="6" />
      <path d="M15 0V20M0 10H30" stroke="#C8102E" stroke-width="3.4" />
    {:else if country === "US"}
      <rect width="30" height="20" fill="#fff" />
      {#each [0, 2, 4, 6, 8, 10, 12] as i}<rect y={i * 1.54} width="30" height="1.54" fill="#B22234" />{/each}
      <rect width="13" height="10.8" fill="#3C3B6E" />
    {:else if country === "CA"}
      <rect width="30" height="20" fill="#fff" /><rect width="7.5" height="20" fill="#D80621" /><rect x="22.5" width="7.5" height="20" fill="#D80621" />
      <path d="M15 4.5l1.4 2.6 1.8-.8-.6 3.4 1.9-1.2.4 1.4 1.6-.3-1 2.2.8.5L17 14.4l.2 1.6h-4.4l.2-1.6-4.3-2.1.8-.5-1-2.2 1.6.3.4-1.4 1.9 1.2-.6-3.4 1.8.8z" fill="#D80621" />
    {:else if country === "BR"}
      <rect width="30" height="20" fill="#009C3B" /><path d="M15 2.5L27 10 15 17.5 3 10z" fill="#FFDF00" /><circle cx="15" cy="10" r="4.2" fill="#002776" />
    {:else if country === "JP"}
      <rect width="30" height="20" fill="#fff" /><circle cx="15" cy="10" r="5.5" fill="#BC002D" />
    {:else if country === "KR"}
      <rect width="30" height="20" fill="#fff" />
      <path d="M10 10a5 5 0 0 1 10 0z" fill="#CD2E3A" /><path d="M10 10a5 5 0 0 0 10 0z" fill="#0047A0" />
      <path d="M4 4.5l3 2M4 15.5l3-2M26 4.5l-3 2M26 15.5l-3-2" stroke="#000" stroke-width="1.4" />
    {:else if country === "CN"}
      <rect width="30" height="20" fill="#EE1C25" />
      <path d="M6 2.5l1.2 3.6h3.8l-3 2.2 1.1 3.6L6 9.7l-3.1 2.2L4 8.3 1 6.1h3.8z" fill="#FFFF00" />
    {/if}
  </svg>
{:else if code}
  <span class="code" aria-hidden="true">{code}</span>
{:else}
  <span class="none" aria-hidden="true"></span>
{/if}

<style>
  .flag { width: 21px; height: 14px; flex: none; border-radius: 2px; box-shadow: 0 0 0 1px rgba(127, 127, 127, 0.35); }
  .code, .none { width: 21px; height: 14px; flex: none; display: inline-flex; align-items: center; justify-content: center; }
  .code { font-size: 8px; font-weight: 700; color: var(--tx3); border: 1px solid var(--line); border-radius: 2px; }
</style>
