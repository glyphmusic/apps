// Entry: a reset asked for in the web player wipes the browser's data first,
// before any module (several read localStorage when they load) starts.
import { wipeIfAsked } from "./lib/api/web-reset";

void wipeIfAsked().finally(() => import("./boot"));
