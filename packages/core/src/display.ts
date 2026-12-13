// How an activity reads, shared by the SVG card and the website widget so the
// two always say the same thing.

import type { Activity, AppTotal, Category, Range } from "./types.ts";
import type { IconName } from "./icons.ts";

export const VERBS: Record<Category, string> = { music: "Listening to", game: "Playing", app: "Using" };
export const CATEGORY_ICONS: Record<Category, IconName> = { music: "note", game: "game", app: "window" };
export const RANGE_TITLES: Record<Range, string> = { today: "Today", week: "This Week", month: "This Month" };

/** "under a minute", "12 min", "1h 05m" */
export function duration(ms: number): string {
  const mins = Math.floor(Math.max(0, ms) / 60_000);
  if (mins < 1) return "under a minute";
  if (mins < 60) return `${mins} min`;
  return `${Math.floor(mins / 60)}h ${String(mins % 60).padStart(2, "0")}m`;
}

export function ago(then: number, now: number): string {
  const mins = Math.max(1, Math.round((now - then) / 60_000));
  if (mins < 60) return `${mins}m ago`;
  const hours = Math.round(mins / 60);
  if (hours < 24) return `${hours}h ago`;
  return `${Math.round(hours / 24)}d ago`;
}

export interface Described {
  icon: IconName;
  verb: string;
  primary: string;
  secondary: string;
}

export function describe(a: Activity, now: number): Described {
  const icon = CATEGORY_ICONS[a.category] ?? "window";
  const verb = VERBS[a.category] ?? "Using";
  const elapsed = `for ${duration(now - a.start)}`;
  if (a.category === "music") {
    return { icon, verb, primary: a.title || a.name, secondary: [a.detail, a.title ? a.name : null].filter(Boolean).join(" · ") };
  }
  if (a.background) return { icon, verb: "Background", primary: a.name, secondary: `Background · ${duration(now - a.start)}` };
  return { icon, verb, primary: a.name, secondary: a.title ? `${elapsed} · ${a.title}` : elapsed };
}

/** One row per app. Background time never contributes to screen time. */
export function totalTime(a: AppTotal): string {
  if (!a.backgroundMs) return duration(a.ms);
  const compact = (ms: number) => ms < 60_000 ? "<1 min" : duration(ms);
  return [a.ms ? compact(a.ms) : "", `Background ${compact(a.backgroundMs)}`].filter(Boolean).join(" · ");
}

/** What is shown when nothing is live. */
export function awayLine(lastSeen: number | null, now: number): string {
  return lastSeen ? `Last active ${ago(lastSeen, now)}` : "";
}
