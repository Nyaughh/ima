// A small typed client for the public endpoints. The widget uses it; so can a
// site that wants to draw its own display, and the mobile app later.

import type { HistoryResponse, NowResponse, Range } from "@ima/core";

export class ImaError extends Error {
  status: number;
  constructor(status: number, message: string) {
    super(message);
    this.status = status;
  }
}

export interface Client {
  now(handle: string, signal?: AbortSignal): Promise<NowResponse>;
  history(handle: string, range?: Range, signal?: AbortSignal): Promise<HistoryResponse>;
  /** URL of the SVG card, for an <img> or a README. */
  cardUrl(handle: string, params?: Record<string, string>): string;
}

export function createClient(base: string, options: { fetch?: typeof fetch; key?: string } = {}): Client {
  const root = base.replace(/\/+$/, "");
  const doFetch = options.fetch ?? globalThis.fetch.bind(globalThis);

  async function get<T>(path: string, signal?: AbortSignal): Promise<T> {
    const res = await doFetch(`${root}${path}`, {
      signal,
      headers: options.key ? { Authorization: `Bearer ${options.key}` } : undefined,
    });
    if (!res.ok) {
      const body = (await res.json().catch(() => null)) as { error?: string } | null;
      throw new ImaError(res.status, body?.error ?? `request failed (${res.status})`);
    }
    return (await res.json()) as T;
  }

  const user = (handle: string) => `/u/${encodeURIComponent(handle)}`;
  return {
    now: (handle, signal) => get(`${user(handle)}/now.json`, signal),
    history: (handle, range = "today", signal) => get(`${user(handle)}/history.json?range=${range}`, signal),
    cardUrl: (handle, params = {}) => {
      const query = new URLSearchParams(params).toString();
      return `${root}${user(handle)}/card.svg${query ? `?${query}` : ""}`;
    },
  };
}
