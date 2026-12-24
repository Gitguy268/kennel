import { svelte } from '@sveltejs/vite-plugin-svelte'
import { defineConfig } from 'vitest/config'

export default defineConfig({
  plugins: [svelte()],
  clearScreen: false,
  server: { port: 1440, strictPort: true, watch: { ignored: ['**/src-tauri/**'] } },
  build: { target: ['es2023', 'safari16.4'], chunkSizeWarningLimit: 2000 },
  test: { include: ['tests/*.test.ts'] },
})
