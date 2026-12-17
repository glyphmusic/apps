import type { Component } from "svelte";

export type LazyLoader<P extends Record<string, any> = any> = () => Promise<{ default: Component<P, any, any> }>;

const cache = new WeakMap<LazyLoader<any>, Component<any, any, any>>();
const inflight = new WeakMap<LazyLoader<any>, Promise<Component<any, any, any>>>();

export function peekLazy<P extends Record<string, any>>(load: LazyLoader<P>): Component<P, any, any> | undefined {
  return cache.get(load) as Component<P, any, any> | undefined;
}

export function loadLazy<P extends Record<string, any>>(load: LazyLoader<P>): Promise<Component<P, any, any>> {
  const hit = cache.get(load);
  if (hit) return Promise.resolve(hit as Component<P>);
  let pending = inflight.get(load);
  if (!pending) {
    pending = load().then(
      (mod) => {
        cache.set(load, mod.default);
        inflight.delete(load);
        return mod.default;
      },
      (err) => {
        inflight.delete(load);
        throw err;
      },
    );
    inflight.set(load, pending);
  }
  return pending as Promise<Component<P>>;
}
