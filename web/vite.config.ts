import { defineConfig } from 'vite'

export default defineConfig({
  build: {
    rolldownOptions: {
      onwarn(warning, show) {
        // Lucide also ships React Server Component boundaries. This app has one client entry.
        if (warning.code === 'MODULE_LEVEL_DIRECTIVE' && warning.id?.includes('/lucide-react/')) return
        show(warning)
      },
    },
  },
})
