import { sveltekit } from '@sveltejs/kit/vite';
import { defineConfig } from 'vite';

const target = process.env.MARQUEE_API ?? 'http://localhost:8070';
export default defineConfig({
  plugins: [sveltekit()],
  server: { proxy: { '/api': target, '/mcp': target, '/media': target, '/ws': { target, ws: true } } }
});
