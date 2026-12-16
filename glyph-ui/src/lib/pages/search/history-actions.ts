import { app } from "../../state.svelte";
import type { SearchItem } from "../../api/types";
import { profileHandle } from "./history-filter";

export function openSearchProfile(handle: string) {
  app.openProfilePage(handle);
  void app.pickSearch({ kind: "query", text: "@" + handle.toLowerCase() });
}

export function pickHistory(item: SearchItem) {
  if (item.kind === "query") {
    const handle = profileHandle(item);
    if (handle) openSearchProfile(handle);
    else app.searchFor(item.text);
    return;
  }
  if (item.kind === "song") app.playOne(item.track);
  else app.openArtistPage(item.name);
  void app.pickSearch(item);
}
