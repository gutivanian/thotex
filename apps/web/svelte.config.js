import adapter from '@sveltejs/adapter-static';
import { vitePreprocess } from '@sveltejs/vite-plugin-svelte';

/** @type {import('@sveltejs/kit').Config} */
const config = {
	preprocess: vitePreprocess(),
	kit: {
		adapter: adapter({
			// SPA mode: every route is client-rendered; unknown paths fall back
			// to index.html so the client router takes over.
			fallback: 'index.html'
		})
	}
};

export default config;
