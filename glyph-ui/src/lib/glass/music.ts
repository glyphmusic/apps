import { createContext } from "svelte";

export const [useWideMusic, provideWideMusic] = createContext<() => boolean>();

// Tab order and icons from rust-glass examples/showcase/src/pages/player.rs.
// The rg-* masks are the corresponding paths from rust-glass/src/icon.rs.
export const musicTabs = ["home", "new", "radio", "library", "search"] as const;
export const musicIcons = {
  home: "rg-home", new: "rg-grid", radio: "rg-wifi", library: "rg-music", search: "rg-search",
};
