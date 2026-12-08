import path from 'node:path';
import { defineConfig } from 'vite';
import react from '@vitejs/plugin-react';

function resolveApp(mode: string): 'creator' | 'review' | 'receiver' {
  const candidate = process.env.APP ?? mode;
  return candidate === 'review' || candidate === 'receiver' ? candidate : 'creator';
}

const bases: Record<string, string> = {
  creator: '/creator/',
  review: '/review/',
  receiver: '/',
};

const projectRoot = __dirname;

export default defineConfig(({ mode }) => {
  const app = resolveApp(mode);
  return {
  root: path.resolve(projectRoot, 'src', app),
  base: bases[app],
  plugins: [react()],
  build: {
    outDir: path.resolve(projectRoot, 'dist', app),
    emptyOutDir: true,
  },
  server: {
    port: 5173,
    fs: { allow: [projectRoot] },
    proxy: {
      '/api': {
        target: process.env.API_TARGET ?? 'http://127.0.0.1:8787',
        changeOrigin: true,
      },
    },
  },
  };
});
