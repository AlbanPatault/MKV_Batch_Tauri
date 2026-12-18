// Tauri doesn't have a Node.js server to do proper SSR
// so we use adapter-static with a fallback to index.html to put the site in SPA mode
// See: https://svelte.dev/docs/kit/single-page-apps
export const ssr = false;

export async function load() {
  // Opened in a plain browser during development: fake the Rust side to preview the UI
  if (import.meta.env.DEV && !("__TAURI_INTERNALS__" in window && "invoke" in (window as any).__TAURI_INTERNALS__)) {
    await import("$lib/devmock");
  }
}
