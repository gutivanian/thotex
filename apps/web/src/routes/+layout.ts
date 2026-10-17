// ThoTeX is a pure client-side SPA (served statically by thotex-api, or via
// `vite dev` locally). Disable SSR so browser-only code (localStorage,
// WebSocket, CodeMirror) never executes during the static build.
export const ssr = false;
