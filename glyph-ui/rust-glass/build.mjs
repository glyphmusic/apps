// Regenerate the lazy web module with Node, rustup's wasm32-unknown-unknown
// target and wasm-bindgen-cli 0.2.130. The app builds from the bundled module.
// Upstream glyphmusic/rust-glass 1eabdce61117090e0172adeb7120c7d68e283d46.
import { cpSync, existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { execFileSync } from "node:child_process";
import { resolve, join } from "node:path";

const source = resolve(process.argv[2] ?? join(import.meta.dirname, "../../../../rust-glass"));
const out = resolve(import.meta.dirname, "../src/lib/glass/runtime");
const root = resolve(import.meta.dirname, "../../target/glass-source");
const crate = "crates/rust-glass";
const src = crate + "/src/";
mkdirSync(root, { recursive: true });
mkdirSync(out, { recursive: true });
const copy = file => cpSync(join(source, file), join(root, file), { recursive: true });
for (const file of ["Cargo.toml", "Cargo.lock", "README.md", crate]) copy(file);
for (const font of ["Inter", "JetBrainsMono"]) {
  cpSync(join(source, crate, "fonts", font + "-OFL.txt"), join(import.meta.dirname, "../public", font + "-OFL.txt"));
}
function replace(file, before, after) {
  const path = join(root, file);
  const text = readFileSync(path, "utf8");
  if (!text.includes(before)) throw Error("Unexpected rust-glass version in " + file);
  writeFileSync(path, text.replace(before, after));
}
replace("Cargo.toml", ', "examples/showcase"', "");
replace(crate + "/Cargo.toml", "[dependencies]", '[lib]\ncrate-type = ["cdylib"]\n\n[dependencies]');
cpSync(join(import.meta.dirname, "host.rs"), join(root, src, "web.rs"));

// Upstream presents an opaque window. Preserve premultiplied alpha so only
// the controls cover Glyph. A transparent frame cannot clear old pixels by
// blending a transparent rectangle, so redraw the small widget atlas in full.
replace(src + "app.rs", "config.format = format;", "config.format = format;\n        config.alpha_mode = wgpu::CompositeAlphaMode::PreMultiplied;");
replace(src + "gpu/mod.rs", "TextureFormat::Rgb10a2Unorm", "TextureFormat::Rgba8Unorm");
replace(src + "gpu/mod.rs", "b: c[2] as f64, a: 1.0", "b: c[2] as f64, a: c[3] as f64");
replace(src + "gpu/mod.rs", "if self.full_redraw {", "if self.full_redraw || data.clear[3] < 1.0 {");
replace(src + "gpu/blur.wgsl", "return vec4f(c + n / 255.0, 1.0);", "return textureLoad(src, vec2i(p), 0);");

// The fill ends under the middle of the thumb, so a lifted lens is centered on
// the end of the fill instead of showing it at one side.
replace(src + "widgets/slider.rs", `        let progress = fraction(d.pos.value);
        if progress > 0.0 {
            let mut fill = track;
            fill.max.x = track.min.x + track.width() * progress;`, `        {
            let mut fill = track;
            fill.max.x = ox + d.pos.value.clamp(x0, x1);`);

// The showcase draws glass over an opaque window. Here the backdrop is the
// transparent atlas, so a lifted thumb would show black instead of the page.
// Shade the glass over an assumed page color, keep track of how much of it
// covers the page, and let the page show through the rest.
// Only the body shaders `fs` and `fs_blurred`, which follow it.
function patchAll(file, pattern, after, count) {
  const path = join(root, file);
  const text = readFileSync(path, "utf8");
  const start = text.indexOf("fn fs(in: VOut)");
  const end = text.indexOf("fn fs_plain(");
  if (start < 0 || end < start) throw Error("Unexpected rust-glass version in " + file);
  const body = text.slice(start, end);
  const found = body.match(pattern)?.length ?? 0;
  if (found !== count) throw Error(`Unexpected rust-glass version in ${file}: ${pattern} matched ${found} times`);
  writeFileSync(path, text.slice(0, start) + body.replace(pattern, after) + text.slice(end));
}
const glassShader = src + "gpu/glass.wgsl";
const over = (pattern, weight) =>
  patchAll(glassShader, pattern, (_, line, indent) => `${line}\n${indent}al = mix(al, 1.0, ${weight});`, 2);
patchAll(glassShader, /\n(    \/\/ Light from the wider surroundings spills onto the edge\.\n)?    if \(g\.light_spill > 0\.0 && G\.quality < 1\.5\) \{/g, block => `
    let page = mix(vec3f(0.93), vec3f(0.11), g.tint.z);
    let bg_uv = clamp(base + n * shift, vec2f(0.5), G.size - 0.5) / G.tex_size;
    var al = textureSampleLevel(backdrop, samp, bg_uv, clamp(log2(1.0 + 0.75 * blur), 0.0, 5.0)).a;
    c += page * (1.0 - al);${block}`, 2);
patchAll(glassShader, /let echo = textureSampleLevel\(backdrop, samp, uv, lod\)\.rgb;/g,
  "let echo4 = textureSampleLevel(backdrop, samp, uv, lod);\n        let echo = echo4.rgb + page * (1.0 - echo4.a);", 2);
patchAll(glassShader, /(\n( +)c = mix\(c, echo, (strength \* op \* clamp\(g\.rim, 0\.0, 1\.0\))\);)/g,
  (_, line, indent, w) => `${line}\n${indent}al = mix(al, echo4.a, ${w});`, 2);
over(/(\n( +)c = mix\(c, mix\((?:s0|f)\.tint\.rgb, toned, g\.tint\.a\), ta\);)/g, "ta");
over(/(\n( +)c = c \* \(1\.0 - g\.inner_shadow \* e \* e \* near \* op\);)/g, "g.inner_shadow * e * e * near * op");
over(/(\n( +)c = mix\(c, vec3f\(1\.0\), g\.inner_glow \* e \* e \* far \* op\);)/g, "g.inner_glow * e * e * far * op");
over(/(\n( +)c = mix\(c, body_c \* 0\.5, k\);)/g, "k");
over(/(\n( {8})c = mix\(c, toward, band \* band \* mix\(0\.05, 0\.0, g\.tint\.z\) \* op\);)/g, "band * band * mix(0.05, 0.0, g.tint.z) * op");
over(/(\n( +)c = mix\(c, rim_rgb, rim_a\);)/g, "rim_a");
over(/(\n( +)c = mix\(c, vec3f\(1\.0\), g\.brightness \* op\);)/g, "g.brightness * op");
over(/(\n( +)c = mix\(c, vec3f\(1\.0\), clamp\(press \+ catch_light, 0\.0, 0\.62\) \* op\);)/g, "clamp(press + catch_light, 0.0, 0.62) * op");
patchAll(glassShader, /\n    let a = cov \* fade \* m;\n    return vec4f\(clamp\(c, vec3f\(0\.0\), vec3f\(1\.0\)\) \* a, a\);/g, `
    let a = cov * fade * m;
    let k = clamp(al, 0.0, 1.0);
    let pc = clamp(clamp(c, vec3f(0.0), vec3f(1.0)) - page * (1.0 - k), vec3f(0.0), vec3f(k));
    return vec4f(pc * a, k * a);`, 2);
const target = "wasm32-unknown-unknown";
const options = { cwd: root, stdio: "inherit", env: { ...process.env, RUSTC_WRAPPER: "" } };
execFileSync("cargo", ["build", "--release", "--target", target, "--target-dir", join(root, "../glass-web")], options);
const local = join(source, "target/web-tools/wasm-bindgen" + (process.platform === "win32" ? ".exe" : ""));
execFileSync(existsSync(local) ? local : "wasm-bindgen", ["--target", "web", "--out-dir", out,
  join(root, "../glass-web", target, "release/rust_glass.wasm")], options);
