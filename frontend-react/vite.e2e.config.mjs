// Config temporal SOLO para la verificación E2E (borrar tras usar).
// El proxy /api apunta al 34200 porque el 34187 está ocupado por el proxy
// de santuariotaku de otra sesión.
import { defineConfig } from 'vite';
import react from '@vitejs/plugin-react';

export default defineConfig({
  plugins: [react()],
  server: {
    port: 5199,
    proxy: {
      '/api': 'http://127.0.0.1:34200',
      '/storage': 'http://127.0.0.1:34200',
    },
  },
});
