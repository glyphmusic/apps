export interface MatchPerson {
  handle: string;
  avatar?: string | null;
}

async function portrait(src?: string | null) {
  if (!src) return null;
  const image = new Image();
  image.crossOrigin = "anonymous";
  image.src = src;
  try {
    await image.decode();
    return image;
  } catch { return null; }
}

// Draw every option once per batch, avoiding repeats at batch boundaries.
function shuffledIndex(count: number) {
  let previous = -1;
  const remaining: number[] = [];
  return () => {
    if (!remaining.length) {
      for (let i = 0; i < count; i++) remaining.push(i);
    }
    const choices = remaining.filter((index) => index !== previous);
    previous = choices[Math.floor(Math.random() * choices.length)];
    remaining.splice(remaining.indexOf(previous), 1);
    return previous;
  };
}

const palettes = [
  { wave: ["#ff608a", "#ffae85", "#ffdf80"], score: "#ffe1cf", base: "#1d1014" },
  { wave: ["#8273ff", "#53caff", "#69ffdc"], score: "#c5efff", base: "#0c1423" },
  { wave: ["#ffe36f", "#84f588", "#2cd9bf"], score: "#daffce", base: "#0c1c15" },
  { wave: ["#7285ff", "#c18cff", "#ff70c4"], score: "#eedaff", base: "#190f24" },
  { wave: ["#ff8b55", "#ff559d", "#aa73ff"], score: "#ffdaeb", base: "#210e1b" },
];
const nextPalette = shuffledIndex(palettes.length);
const nextShape = shuffledIndex(4);
const asciiFont = '500 11px "JetBrains Mono"';

function drawRibbon(ctx: CanvasRenderingContext2D, colors: string[]) {
  const between = (min: number, max: number) => min + Math.random() * (max - min);
  const high = () => between(95, 175);
  const low = () => between(405, 495);
  const left = between(150, 255), right = between(945, 1050);
  const center = between(495, 705);
  const shapes = [
    [[-65, low()], [left, high()], [center, low()], [right, high()], [1265, low()]],
    [[-65, high()], [left, low()], [center, high()], [right, low()], [1265, high()]],
    [[-65, low()], [left, high()], [right, low()], [1265, high()]],
    [[-65, high()], [left, low()], [right, high()], [1265, low()]],
  ];
  const points = shapes[nextShape()];
  // Sample the ribbon on a character grid. Brighter cells get denser glyphs.
  const layer = document.createElement("canvas");
  layer.width = ctx.canvas.width;
  layer.height = ctx.canvas.height;
  const ink = layer.getContext("2d")!;
  const cell = 7;
  const filters = "filter" in ink;
  ink.save();
  ink.beginPath();
  ink.moveTo(points[0][0], points[0][1]);
  for (let i = 1; i < points.length; i++) {
    const [x0, y0] = points[i - 1];
    const [x1, y1] = points[i];
    const bend = (x1 - x0) * between(0.33, 0.58);
    ink.bezierCurveTo(x0 + bend, y0, x1 - bend, y1, x1, y1);
  }
  ink.lineWidth = between(48, 65);
  if (filters) ink.filter = "blur(23px)";
  ink.stroke();
  ink.restore();
  const mask = ink.getImageData(0, 0, layer.width, layer.height).data;
  ink.clearRect(0, 0, layer.width, layer.height);

  const light = ink.createLinearGradient(0, 0, layer.width, 0);
  colors.forEach((color, i) => light.addColorStop(i / (colors.length - 1), color));
  ink.fillStyle = light;
  ink.font = asciiFont + ", monospace";
  ink.textAlign = "center";
  ink.textBaseline = "middle";
  const ramp = ".:-=+*#%@";
  for (let y = 5; y < layer.height; y += 10) {
    for (let x = 3; x < layer.width; x += cell) {
      const density = mask[(y * layer.width + x) * 4 + 3] / 255;
      if (density < 0.025) continue;
      const index = Math.floor(density * 9 + between(-0.7, 1.1));
      ink.globalAlpha = Math.min(1, 0.25 + density);
      ink.fillText(ramp[Math.max(0, Math.min(index, ramp.length - 1))], x, y);
    }
  }

  ctx.save();
  // Blur the glyphs themselves as well as their glow, leaving the foreground sharp.
  for (const radius of [24, 2.2]) {
    if (filters) {
      ctx.filter = "blur(" + radius + "px)";
      ctx.drawImage(layer, 0, 0);
    } else {
      // WebViews without canvas filters soften the grid by resampling it.
      const small = document.createElement("canvas");
      small.width = Math.round(layer.width / (2 * radius));
      small.height = Math.round(layer.height / (2 * radius));
      const reduced = small.getContext("2d")!;
      reduced.imageSmoothingQuality = "high";
      reduced.drawImage(layer, 0, 0, small.width, small.height);
      ctx.drawImage(small, 0, 0, layer.width, layer.height);
    }
  }
  ctx.restore();
}

export async function matchCard(left: MatchPerson, right: MatchPerson, score: string, title: string) {
  const canvas = document.createElement("canvas");
  canvas.width = 1200;
  canvas.height = 630;
  const ctx = canvas.getContext("2d")!;
  const [a, b] = await Promise.all([
    portrait(left.avatar), portrait(right.avatar),
    document.fonts.load("700 172px Figtree"),
    document.fonts.load(asciiFont),
  ]);
  ctx.textAlign = "center";
  ctx.textBaseline = "middle";
  const palette = palettes[nextPalette()];
  const bg = ctx.createLinearGradient(0, 0, 0, canvas.height);
  bg.addColorStop(0, palette.base);
  bg.addColorStop(1, "#08090c");
  ctx.fillStyle = bg;
  ctx.fillRect(0, 0, canvas.width, canvas.height);

  drawRibbon(ctx, palette.wave);

  function label(text: string, x: number, y: number, size: number, width: number, color = "#fff8f5") {
    ctx.font = "700 " + size + "px Figtree, sans-serif";
    ctx.fillStyle = color;
    const measured = ctx.measureText(text).width;
    if (measured > width) ctx.font = "700 " + (size * width / measured) + "px Figtree, sans-serif";
    ctx.save();
    ctx.shadowColor = "#0e0a0e";
    ctx.shadowBlur = 12;
    ctx.lineJoin = "round";
    ctx.lineWidth = 9;
    ctx.strokeStyle = "rgba(14, 10, 14, 0.8)";
    ctx.strokeText(text, x, y);
    ctx.shadowBlur = 0;
    ctx.fillText(text, x, y);
    ctx.restore();
  }
  function person(p: MatchPerson, image: HTMLImageElement | null, x: number) {
    ctx.save();
    ctx.beginPath();
    ctx.arc(x, 290, 98, 0, Math.PI * 2);
    ctx.fillStyle = palette.base;
    ctx.fill();
    ctx.fillStyle = palette.wave[1] + "55";
    ctx.fill();
    ctx.clip();
    if (image) {
      const w = image.naturalWidth, h = image.naturalHeight, side = Math.min(w, h);
      ctx.drawImage(image, (w - side) / 2, (h - side) / 2, side, side, x - 98, 192, 196, 196);
    } else {
      label(p.handle[0].toUpperCase(), x, 294, 96, 150);
    }
    ctx.restore();
    label("@" + p.handle, x, 444, 38, 390);
  }
  label(title, 600, 94, 48, 1080);
  person(left, a, 226);
  person(right, b, 974);
  label(score, 600, 274, 172, 452, palette.score);
  label("Glyph", 600, 562, 34, 200, "#c2c2ca");
  return new Promise<File>((resolve, reject) => {
    canvas.toBlob((blob) => blob
      ? resolve(new File([blob], "glyph-taste-match.png", { type: "image/png" }))
      : reject(new Error("PNG encoding failed")), "image/png");
  });
}
