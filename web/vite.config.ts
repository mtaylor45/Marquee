import adapter from '@sveltejs/adapter-static';
import { sveltekit } from '@sveltejs/kit/vite';
import { vitePreprocess } from '@sveltejs/vite-plugin-svelte';
import { defineConfig } from 'vite';

const target = process.env.MARQUEE_API ?? 'http://localhost:8070';
export default defineConfig({
  plugins: [sveltekit({ preprocess: vitePreprocess(), adapter: adapter({ fallback: 'index.html' }) })],
  server: { proxy: { '/api': target, '/mcp': target, '/media': target, '/ws': { target, ws: true } } }
});
