// Display options. The card reads them from the query string and the widget
// from element attributes; both end up here so they mean the same thing.

import { CATEGORIES, RANGES, type Activity, type Category, type Range } from "./types.ts";

export const LAYOUTS = ["card", "compact", "today"] as const;
export type Layout = (typeof LAYOUTS)[number];

export interface DisplayOptions {
  layout: Layout;
  /** Heading text; empty means the layout's default. */
  title: string;
  hideTitle: boolean;
  /** Categories left out of the display. */
  hide: Category[];
  /** Most rows shown. */
  max: number;
  range: Range;
  width: number;
  /** App icons and track covers in place of the line icons; `art=0` turns them off. */
  pictures: boolean;
}

export type Params = Record<string, string | undefined>;

const flag = (v: string | undefined) => v === "1" || v === "true" || v === "";

export function displayOptions(q: Params): DisplayOptions {
  const layout = (LAYOUTS as readonly string[]).includes(q.layout ?? "") ? (q.layout as Layout) : "card";
  const range = (RANGES as readonly string[]).includes(q.range ?? "") ? (q.range as Range) : "today";
  const hide = String(q.hide ?? "")
    .split(",")
    .map((s) => s.trim())
    .filter((s): s is Category => (CATEGORIES as readonly string[]).includes(s));
  const max = /^\d{1,3}$/.test(q.max ?? "") ? Math.max(1, Number(q.max)) : layout === "today" ? 5 : 128;
  const width = /^\d{3}$/.test(q.width ?? "") ? Math.min(600, Math.max(260, Number(q.width))) : 460;
  return { layout, title: String(q.title ?? "").slice(0, 60), hideTitle: flag(q.hide_title), hide, max, range, width, pictures: q.art !== "0" && q.art !== "false" };
}

const ORDER: Record<Category, number> = { game: 0, music: 1, app: 2 };

/** The live activities a display shows, most interesting first. */
export function visible(activities: Activity[], o: DisplayOptions): Activity[] {
  return activities
    .filter((a) => !o.hide.includes(a.category))
    .sort((a, b) => Number(!!a.background) - Number(!!b.background) || (ORDER[a.category] ?? 9) - (ORDER[b.category] ?? 9) || b.start - a.start)
    .slice(0, o.max);
}
