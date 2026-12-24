import { defineConfig, type HtmlTagDescriptor, type IndexHtmlTransformContext, type Plugin } from "vite";
import { svelte } from "@sveltejs/vite-plugin-svelte";
import { fileURLToPath } from "node:url";
import { readFileSync } from "node:fs";
import { join } from "node:path";

// Icons, fonts and UI strings stay in glyph-apps/assets (one copy for the
// whole repo); the UI imports them from there.
const assets = fileURLToPath(new URL("../assets", import.meta.url));
const version = JSON.parse(readFileSync(new URL("./package.json", import.meta.url), "utf8")).version as string;

const WEB_MANIFEST = JSON.stringify({
  id: "/web/",
  name: "Glyph",
  short_name: "Glyph",
  description: "Every song, one quiet player.",
  start_url: "/web/",
  scope: "/web/",
  display: "standalone",
  display_override: ["standalone", "minimal-ui"],
  background_color: "#030303",
  theme_color: "#030303",
  categories: ["music", "entertainment"],
  icons: [
    { src: "/web/icon-64.png", sizes: "64x64", type: "image/png", purpose: "any" },
    { src: "/web/icon-192.png", sizes: "192x192", type: "image/png", purpose: "any" },
    { src: "/web/icon-256.png", sizes: "256x256", type: "image/png", purpose: "any" },
    { src: "/web/icon-512.png", sizes: "512x512", type: "image/png", purpose: "any" },
    { src: "/web/icon-maskable-512.png", sizes: "512x512", type: "image/png", purpose: "maskable" },
  ],
  shortcuts: [
    { name: "Search", url: "/web/search", icons: [{ src: "/web/icon-192.png", sizes: "192x192", type: "image/png" }] },
    { name: "Library", url: "/web/library", icons: [{ src: "/web/icon-192.png", sizes: "192x192", type: "image/png" }] },
    { name: "Liked Songs", url: "/web/liked", icons: [{ src: "/web/icon-192.png", sizes: "192x192", type: "image/png" }] },
  ],
}, null, 2);

const PWA_ICONS = [
  "apple-touch-icon.png",
  "icon-192.png",
  "icon-256.png",
  "icon-512.png",
  "icon-maskable-512.png",
] as const;

function buildServiceWorker(cacheId: string, critical: string[] = [], essential: string[] = []): string {
  return `// Glyph Web App service worker: caches the app shell and immutable hashed
// bundles so Glyph launches fast from the home screen and works cleanly as an
// installable PWA. API requests (/v1/*) and cross-origin audio streams are
// never intercepted.
const CACHE = ${JSON.stringify(cacheId)};
const CRITICAL = ${JSON.stringify([
  "/web/",
  "/web/index.html",
  "/web/manifest.webmanifest",
  "/web/icon-64.png",
  "/web/icon-192.png",
  "/web/icon-256.png",
  "/web/apple-touch-icon.png",
  ...critical,
])};
const ESSENTIAL = ${JSON.stringify(essential)};

self.addEventListener("install", (event) => {
  event.waitUntil(
    caches.open(CACHE)
      .then((cache) =>
        // Critical shell and full boot graph must succeed before activation so
        // an incomplete install never wipes a working offline cache.
        cache.addAll(CRITICAL).then(() =>
          Promise.allSettled(ESSENTIAL.map((u) => cache.add(u))),
        ),
      )
      .then(() => self.skipWaiting()),
  );
});

self.addEventListener("activate", (event) => {
  event.waitUntil(
    caches.keys()
      .then((keys) => Promise.all(keys.filter((k) => k.startsWith("glyph-web-") && k !== CACHE).map((k) => caches.delete(k))))
      .then(() => self.clients.claim()),
  );
});

self.addEventListener("fetch", (event) => {
  const req = event.request;
  if (req.method !== "GET") return;
  const url = new URL(req.url);
  if (url.origin !== self.location.origin) return;
  if (!url.pathname.startsWith("/web/")) return;
  if (url.pathname === "/web/sw.js") return;

  // Navigation requests under /web/*: network-first so updates land immediately,
  // falling back to this SW version's immutable cached shell if offline. Never
  // overwrite the active cache's index.html with online HTML, so a failed SW
  // update cannot leave offline fallback pointing at uncached hashed bundles.
  if (req.mode === "navigate") {
    event.respondWith(
      fetch(req).catch(() =>
        caches.open(CACHE).then((c) => c.match("/web/index.html").then((hit) => hit || c.match("/web/"))),
      ),
    );
    return;
  }

  // Hashed bundles (/web/assets/*): immutable cache-first for instant app launches.
  if (url.pathname.startsWith("/web/assets/")) {
    event.respondWith(
      caches.match(req).then((hit) => {
        if (hit) return hit;
        return fetch(req).then((res) => {
          if (res.ok) {
            const copy = res.clone();
            caches.open(CACHE).then((c) => c.put(req, copy)).catch(() => {});
          }
          return res;
        });
      }),
    );
    return;
  }

  // Static app icons and manifest: stale-while-revalidate.
  event.respondWith(
    caches.match(req).then((hit) => {
      const fresh = fetch(req).then((res) => {
        if (res.ok) {
          const copy = res.clone();
          caches.open(CACHE).then((c) => c.put(req, copy)).catch(() => {});
        }
        return res;
      }).catch(() => hit);
      return hit || fresh;
    }),
  );
});
`;
}

type WebBundle = NonNullable<IndexHtmlTransformContext["bundle"]>;

/** Adds the full transitive static import + CSS graph of `seeds` to `out`. */
function collectGraph(bundle: WebBundle, seeds: string[], out: Set<string>) {
  const seen = new Set<string>();
  const queue = [...seeds];
  while (queue.length > 0) {
    const name = queue.shift()!;
    if (seen.has(name)) continue;
    seen.add(name);
    const item = bundle[name];
    if (!item) continue;
    out.add(`/web/${name}`);
    if (item.type === "chunk") {
      const meta = (item as { viteMetadata?: { importedCss?: Set<string> } }).viteMetadata;
      if (meta?.importedCss) {
        for (const css of meta.importedCss) out.add(`/web/${css}`);
      }
      for (const imp of item.imports) {
        if (!seen.has(imp)) queue.push(imp);
      }
    }
  }
}

// When App.svelte shows the phone layout.
const PHONE_LAYOUT = "(max-width: 760px), (pointer: coarse) and (max-width: 1024px)";

/** The app starts as a chain of dynamic imports (main, boot, web backend, phone
 *  layout). Naming those files in the page lets the browser fetch them together.
 *  They are only fetched: main.ts still wipes the data first if a reset was asked. */
function startupPreloads(bundle: WebBundle): HtmlTagDescriptor[] {
  const graph = (...modules: RegExp[]) => {
    const seeds: string[] = [];
    for (const [fileName, item] of Object.entries(bundle)) {
      if (item.type === "chunk" && modules.some((m) => m.test(item.facadeModuleId ?? ""))) seeds.push(fileName);
    }
    const out = new Set<string>();
    collectGraph(bundle, seeds, out);
    // The entry has its own script tag.
    for (const item of Object.values(bundle)) if (item.type === "chunk" && item.isEntry) out.delete(`/web/${item.fileName}`);
    return out;
  };
  const start = graph(/[\\/]src[\\/]boot\.ts$/, /[\\/]src[\\/]lib[\\/]api[\\/]web\.ts$/);
  const phone = graph(/[\\/]src[\\/]lib[\\/]compact[\\/]Compact\.svelte$/);
  // `crossorigin` as on Vite's own tags, or the browser would fetch the file again.
  const tag = (href: string, media?: string): HtmlTagDescriptor => ({
    tag: "link",
    attrs: {
      ...(href.endsWith(".css") ? { rel: "preload", as: "style" } : { rel: "modulepreload" }),
      ...(media ? { media } : {}),
      crossorigin: true,
      href,
    },
    injectTo: "head",
  });
  return [
    ...[...start].map((href) => tag(href)),
    ...[...phone].filter((href) => !start.has(href)).map((href) => tag(href, PHONE_LAYOUT)),
  ];
}

function webPwaPlugin(): Plugin {
  const cacheId = `glyph-web-${version}-${Date.now().toString(36)}`;
  const swSource = buildServiceWorker(cacheId);
  return {
    name: "glyph-web-pwa",
    transformIndexHtml(_html, ctx) {
      return [
        { tag: "link", attrs: { rel: "manifest", href: "/web/manifest.webmanifest" }, injectTo: "head" },
        { tag: "link", attrs: { rel: "apple-touch-icon", sizes: "180x180", href: "/web/apple-touch-icon.png" }, injectTo: "head" },
        { tag: "meta", attrs: { name: "theme-color", content: "#030303" }, injectTo: "head" },
        { tag: "meta", attrs: { name: "mobile-web-app-capable", content: "yes" }, injectTo: "head" },
        { tag: "meta", attrs: { name: "apple-mobile-web-app-capable", content: "yes" }, injectTo: "head" },
        { tag: "meta", attrs: { name: "apple-mobile-web-app-title", content: "Glyph" }, injectTo: "head" },
        { tag: "meta", attrs: { name: "apple-mobile-web-app-status-bar-style", content: "black-translucent" }, injectTo: "head" },
        { tag: "meta", attrs: { name: "format-detection", content: "telephone=no" }, injectTo: "head" },
        // Only a build has a bundle, the dev server does not.
        ...(ctx.bundle ? startupPreloads(ctx.bundle) : []),
      ];
    },
    configureServer(server) {
      server.middlewares.use((req, res, next) => {
        if (req.url === "/web/manifest.webmanifest") {
          res.setHeader("content-type", "application/manifest+json; charset=utf-8");
          res.end(WEB_MANIFEST);
          return;
        }
        if (req.url === "/web/sw.js") {
          res.setHeader("content-type", "text/javascript; charset=utf-8");
          res.setHeader("cache-control", "no-cache");
          res.end(swSource);
          return;
        }
        for (const file of PWA_ICONS) {
          if (req.url === `/web/${file}`) {
            res.setHeader("content-type", "image/png");
            res.end(readFileSync(join(assets, "icons", file)));
            return;
          }
        }
        next();
      });
    },
    generateBundle(_, bundle) {
      // Traverse full transitive static import + CSS graphs so offline PWA boot
      // (entry -> boot -> web backend) and essential interactive routes never
      // miss runtime helpers, stylesheets, or shared chunks.
      const criticalSeeds: string[] = [];
      for (const [fileName, item] of Object.entries(bundle)) {
        if (item.type === "chunk" && item.isEntry) {
          criticalSeeds.push(fileName);
          // main.ts dynamically imports ./boot; include entry dynamic imports in critical boot graph.
          for (const dyn of item.dynamicImports) criticalSeeds.push(dyn);
        } else if (item.type === "chunk" && /^assets\/(boot|web|Compact)-[^/]+\.js$/.test(fileName)) {
          criticalSeeds.push(fileName);
        }
      }
      const criticalSet = new Set<string>();
      collectGraph(bundle, criticalSeeds, criticalSet);

      // Put every remaining emitted JS and CSS chunk into ESSENTIAL (cached via
      // Promise.allSettled on install) so Settings pages, menus, dialogs, Now
      // Playing, Artist, Profile, and locales work offline and across deploys.
      const essentialOnly: string[] = [];
      for (const fileName of Object.keys(bundle)) {
        if (!fileName.startsWith("assets/")) continue;
        if (!fileName.endsWith(".js") && !fileName.endsWith(".css")) continue;
        const url = `/web/${fileName}`;
        if (!criticalSet.has(url)) essentialOnly.push(url);
      }

      this.emitFile({ type: "asset", fileName: "manifest.webmanifest", source: WEB_MANIFEST });
      this.emitFile({
        type: "asset",
        fileName: "sw.js",
        source: buildServiceWorker(cacheId, [...criticalSet], essentialOnly),
      });
      for (const file of PWA_ICONS) {
        this.emitFile({
          type: "asset",
          fileName: file,
          source: readFileSync(join(assets, "icons", file)),
        });
      }
    },
  };
}

export function i18nTomlPlugin(): Plugin {
  const unescape = (s: string) =>
    s.replace(/\\(u[0-9a-fA-F]{4}|U[0-9a-fA-F]{8}|.)/g, (_, c: string) => {
      if (c[0] === "u" || c[0] === "U") return String.fromCodePoint(parseInt(c.slice(1), 16));
      return ({ n: "\n", t: "\t", r: "\r", '"': '"', "\\": "\\", b: "\b", f: "\f" } as Record<string, string>)[c] ?? c;
    });
  return {
    name: "glyph-i18n-toml",
    enforce: "pre",
    load(id) {
      if (!id.endsWith(".toml?i18n")) return null;
      const file = id.replace(/^\/@fs\//, "").slice(0, -"?i18n".length);
      const src = readFileSync(file, "utf8");
      const out: Record<string, string> = {};
      const re = /^\s*"((?:[^"\\]|\\.)*)"\s*=\s*"((?:[^"\\]|\\.)*)"\s*$/gm;
      for (let r; (r = re.exec(src)); ) out[unescape(r[1])] = unescape(r[2]);
      return `export default JSON.parse(${JSON.stringify(JSON.stringify(out))});`;
    },
  };
}

// `--mode web` (npm run build:web / dev:web): the web player for glyph.my/web
// (docs/WEB.md). Same UI, served under /web/, talking to glyph-server.
// Locally `dev:web` forwards /v1 to GLYPH_SERVER (default https://glyph.my);
// audio still comes straight from the providers.
export default defineConfig(({ mode }) => {
  const web = mode === "web";
  const allow = [".", assets, fileURLToPath(new URL("../CHANGELOG.md", import.meta.url))];
  const server = process.env.GLYPH_SERVER || "https://glyph.my";
  return {
    plugins: web ? [i18nTomlPlugin(), svelte(), webPwaPlugin()] : [i18nTomlPlugin(), svelte()],
    base: web ? "/web/" : "/",
    clearScreen: false,
    resolve: { alias: { $assets: assets, $lib: fileURLToPath(new URL("./src/lib", import.meta.url)) } },
    server: web
      ? { port: 1421, strictPort: true, fs: { allow }, proxy: { "/v1": { target: server, changeOrigin: true } } }
      : { port: 1420, strictPort: true, fs: { allow } },
    envPrefix: ["VITE_", "TAURI_ENV_"],
    define: {
      "import.meta.env.VITE_GLYPH_VERSION": JSON.stringify(version),
      "import.meta.env.VITE_GLYPH_WEB": JSON.stringify(web ? "1" : ""),
    },
    build: {
      target: "es2022",
      outDir: web ? "dist-web" : "dist",
      emptyOutDir: true,
      rolldownOptions: {
        // Some modules are imported lazily only to break import cycles (jam,
        // collab), not to get a file of their own.
        checks: { ineffectiveDynamicImport: false, bundlerTimings: false },
        output: {
          codeSplitting: {
            groups: [
              { name: "vendor", test: /[\\/]node_modules[\\/]/, priority: 20 },
            ],
          },
        },
      },
    },
  };
});
