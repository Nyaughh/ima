import { awayLine, describe, duration, iconGroup, RANGE_TITLES, totalTime, visible, type Activity, type DisplayOptions, type HistoryResponse, type NowResponse } from "@ima/core";
import type { Theme } from "@ima/themes";
import { card, esc, PAD, textWidth, truncate } from "./frame.ts";

const NOTHING = "Nothing right now";

/** Data addresses of activities' pictures, keyed by the activity's `art` address. */
export type Pictures = Record<string, string>;

const pictureOf = (a: Activity, pictures: Pictures) => (a.art ? pictures[a.art] : undefined);

/** A picture with slightly rounded corners, cut to a square. */
function image(href: string, x: number, y: number, size: number, clip: string): string {
  return `<clipPath id="${clip}"><rect x="${x}" y="${y}" width="${size}" height="${size}" rx="${size / 6}"/></clipPath><image href="${esc(href)}" x="${x}" y="${y}" width="${size}" height="${size}" preserveAspectRatio="xMidYMid slice" clip-path="url(#${clip})"/>`;
}

/** A heading and one row per live activity. */
export function nowCard(data: NowResponse, t: Theme, o: DisplayOptions, pictures: Pictures = {}): string {
  const W = o.width;
  const title = o.hideTitle ? undefined : o.title || "Right Now";
  const top = title ? 68 : 36;
  const rows = visible(data.activities, o);

  if (!rows.length) {
    const away = awayLine(data.lastSeen, data.at);
    const body = `<text class="x" x="${PAD}" y="${top}">${NOTHING}</text>${away ? `\n<text class="m" x="${PAD}" y="${top + 19}">${esc(away)}</text>` : ""}`;
    return card({ w: W, h: top + (away ? 19 : 0) + 22, t, title, label: NOTHING, body });
  }

  const PITCH = 44;
  // With any picture, every row gets a 32 px square, so the text lines up.
  const big = rows.some((a) => pictureOf(a, pictures));
  const tx = PAD + (big ? 44 : 24);
  const room = W - tx - PAD;
  const said: string[] = [];
  const body = rows
    .map((a, i) => {
      const d = describe(a, data.at);
      const y = top + i * PITCH;
      said.push(`${d.verb} ${d.primary}`);
      const pic = pictureOf(a, pictures);
      const mark = pic ? image(pic, PAD, y - 10.5, 32, `p${i}`) : big ? iconGroup(d.icon, PAD + 8, y - 2.5, t.accent) : iconGroup(d.icon, PAD, y - 12.5, t.accent);
      return `${mark}
<text class="l" x="${tx}" y="${y}" style="font-size:15px">${esc(truncate(d.primary, room, 15.5))}</text>
<text class="m" x="${tx}" y="${y + 19}">${esc(truncate(d.secondary, room, 11.5))}</text>`;
    })
    .join("\n");

  return card({ w: W, h: top + (rows.length - 1) * PITCH + 19 + 19, t, title, label: said.join(", "), body });
}

/** One line, for a tight spot in a README or a site footer. */
export function compactCard(data: NowResponse, t: Theme, o: DisplayOptions, pictures: Pictures = {}): string {
  const W = o.width;
  const H = 44;
  const a = visible(data.activities, o)[0];
  if (!a) {
    const away = awayLine(data.lastSeen, data.at);
    const body = `${iconGroup("clock", 16, 14, t.muted)}
<text x="42" y="27"><tspan class="x">${NOTHING}</tspan>${away ? `<tspan class="m"> · ${esc(away)}</tspan>` : ""}</text>`;
    return card({ w: W, h: H, t, label: NOTHING, body });
  }

  const d = describe(a, data.at);
  const pic = pictureOf(a, pictures);
  const x = pic ? 46 : 42;
  // Widths are estimates, so the pieces are tspans in one text run and the
  // renderer does the exact layout; the estimates only decide where to cut.
  let room = W - x - 16 - textWidth(`${d.verb} `, 11.5);
  const primary = truncate(d.primary, Math.max(60, room * 0.62), 13.5);
  room -= textWidth(primary, 13.5) + textWidth(" · ", 11.5);
  const secondary = room > 40 ? truncate(a.background ? duration(data.at - a.start) : d.secondary, room, 11.5) : "";
  const body = `${pic ? image(pic, 12, 10, 24, "p0") : iconGroup(d.icon, 16, 14, t.accent)}
<text x="${x}" y="27"><tspan class="m">${esc(d.verb)} </tspan><tspan class="l">${esc(primary)}</tspan>${secondary ? `<tspan class="m"> · ${esc(secondary)}</tspan>` : ""}</text>`;
  return card({ w: W, h: H, t, label: `${d.verb} ${d.primary}`, body });
}

/** Time per app over a range, as flat bars. */
export function todayCard(data: HistoryResponse, t: Theme, o: DisplayOptions): string {
  const W = o.width;
  const title = o.hideTitle ? undefined : o.title || RANGE_TITLES[data.range];
  const top = title ? 70 : 34;
  const apps = data.apps.filter((a) => !o.hide.includes(a.category)).slice(0, o.max);

  if (!apps.length) {
    return card({ w: W, h: top + 22, t, title, body: `<text class="x" x="${PAD}" y="${top - 2}">Nothing tracked yet</text>` });
  }

  const PITCH = 34;
  const full = W - PAD * 2;
  const most = Math.max(...apps.map((a) => a.ms + (a.backgroundMs ?? 0)), 1);
  const shown = apps.reduce((sum, a) => sum + a.ms, 0);
  const body = apps
    .map((a, i) => {
      const y = top + i * PITCH;
      const time = totalTime(a);
      return `<text class="x" x="${PAD}" y="${y}">${esc(truncate(a.name, full - textWidth(time, 11.5) - 16, 13))}</text>
<text class="m" x="${W - PAD}" y="${y}" text-anchor="end">${esc(time)}</text>
<rect x="${PAD}" y="${y + 8}" width="${full}" height="4" rx="2" fill="${t.soft}"/>
<rect x="${PAD}" y="${y + 8}" width="${Math.max(4, Math.round(((a.ms + (a.backgroundMs ?? 0)) / most) * full))}" height="4" rx="2" fill="${t.accent}"/>`;
    })
    .join("\n");

  return card({ w: W, h: top + (apps.length - 1) * PITCH + 12 + 20, t, title, subtitle: duration(o.hide.length ? shown : data.totalMs), body });
}
