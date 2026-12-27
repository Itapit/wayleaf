<script lang="ts">
  // The way a trip went, drawn small: each trip's own signature.
  let { line, size = 44 }: { line: [number, number][]; size?: number } = $props();
  const path = $derived.by(() => {
    if (line.length < 2) return "";
    const squeeze = Math.cos(((line[0]?.[1] ?? 0) * Math.PI) / 180);
    const xs = line.map((p) => p[0] * squeeze);
    const ys = line.map((p) => -p[1]);
    const [x0, x1] = [Math.min(...xs), Math.max(...xs)];
    const [y0, y1] = [Math.min(...ys), Math.max(...ys)];
    const span = Math.max(x1 - x0, y1 - y0) || 1;
    const at = (v: number, lo: number, hi: number) => 4 + (36 * (v - (lo + hi) / 2)) / span + 18;
    return xs.map((x, i) => `${i ? "L" : "M"}${at(x, x0, x1).toFixed(1)} ${at(ys[i]!, y0, y1).toFixed(1)}`).join("");
  });
</script>

{#if path}
  <svg width={size} height={size} viewBox="0 0 44 44" aria-hidden="true"><path d={path} /></svg>
{/if}

<style>
  path {
    fill: none;
    stroke: currentColor;
    stroke-width: 2.4;
    stroke-linecap: round;
    stroke-linejoin: round;
  }
</style>
