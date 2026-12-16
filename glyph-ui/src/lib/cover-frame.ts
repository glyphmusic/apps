/** Estimate a solid, symmetric frame from the existing 64 px palette sample.
 * A flat background alone is insufficient: each side needs a sharp inner edge. */
export function coverZoom(pixels: Uint8ClampedArray): number {
  const size = 64;
  const edges = [0, 0, 0, 0];
  for (let side = 0; side < 4; side++) {
    for (let depth = 0; depth <= 8; depth++) {
      const p = side % 2 ? size - 1 - depth : depth;
      let different = 0;
      // Avoid corners, where two sides of the frame meet.
      for (let i = 10; i < size - 10; i++) {
        const index = 4 * (side < 2 ? p * size + i : i * size + p);
        if (Math.abs(pixels[index] - pixels[0]) > 18 ||
            Math.abs(pixels[index + 1] - pixels[1]) > 18 ||
            Math.abs(pixels[index + 2] - pixels[2]) > 18 ||
            Math.abs(pixels[index + 3] - pixels[3]) > 18) different++;
      }
      if (different <= 3) continue;
      if (depth < 2 || different < 18) return 1;
      edges[side] = depth;
      break;
    }
    if (!edges[side]) return 1;
  }
  const inset = Math.max(...edges);
  if (inset - Math.min(...edges) > 1) return 1;
  // Half a sample covers the resampling seam at the inner edge.
  return size / (size - 2 * inset - 1);
}
