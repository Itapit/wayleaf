import { svelte } from "@sveltejs/vite-plugin-svelte";
import { defineConfig } from "vite";

export default defineConfig({
  plugins: [svelte()],
  build: {
    // The app's own rules allow nothing inline from scripts or fonts.
    assetsInlineLimit: 0,
    target: "es2022",
  },
});
