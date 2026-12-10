// The SVG frame and text helpers, matching kofuda's so the cards look related.
// Cards are served through <img>, so everything must be self-contained: no
// external fonts, images or scripts.

import type { Theme } from "@ima/themes";

export const FONT = `-apple-system, BlinkMacSystemFont, "Segoe UI", "Noto Sans", Helvetica, Arial, sans-serif`;
export const PAD = 24;
export const TITLE_Y = 37;

const XML: Record<string, string> = { "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" };
export const esc = (s: unknown) =>
  String(s ?? "")
    .replace(/[\u0000-\u0008\u000B\u000C\u000E-\u001F￾￿]/g, "")
    .replace(/[&<>"']/g, (c) => XML[c]!);

// No font metrics server-side, so widths are estimated per character class.
export function textWidth(str: string, size = 13): number {
  let units = 0;
  for (const ch of String(str)) {
    if (ch.codePointAt(0)! > 0x2e80) units += 1;
    else if ("ilIjtf.,:;'|! ".includes(ch)) units += 0.32;
    else if ("mwMW@".includes(ch)) units += 0.88;
    else if (ch >= "A" && ch <= "Z") units += 0.68;
    else units += 0.56;
  }
  return units * size;
}

export function truncate(str: string, maxPx: number, size = 13): string {
  str = String(str ?? "");
  if (textWidth(str, size) <= maxPx) return str;
  let out = "";
  for (const ch of str) {
    if (textWidth(`${out}${ch}…`, size) > maxPx) break;
    out += ch;
  }
  return `${out.trimEnd()}…`;
}

export interface Frame {
  w: number;
  h: number;
  t: Theme;
  /** Heading, top left; the same size on every card. */
  title?: string;
  /** Small muted text, top right. */
  subtitle?: string;
  body: string;
  /** Accessible name when there is no title. */
  label?: string;
}

export function card({ w, h, t, title, subtitle, body, label }: Frame): string {
  const name = esc(label || title || "card");
  return `<svg xmlns="http://www.w3.org/2000/svg" width="${w}" height="${h}" viewBox="0 0 ${w} ${h}" fill="none" role="img" aria-label="${name}">
<title>${name}</title>
<style>text{font-family:${FONT}}.t{font-weight:600;font-size:16px;fill:${t.title}}.x{font-size:13px;fill:${t.text}}.l{font-weight:600;font-size:13.5px;fill:${t.text}}.m{font-size:11.5px;fill:${t.muted}}</style>
<rect x=".5" y=".5" width="${w - 1}" height="${h - 1}" rx="${Math.min(t.radius, h / 2)}" fill="${t.bg}" stroke="${t.hideBorder ? "none" : t.border}"/>
${title ? `<text class="t" x="${PAD}" y="${TITLE_Y}">${esc(title)}</text>` : ""}${subtitle ? `<text class="m" x="${w - PAD}" y="${TITLE_Y}" text-anchor="end">${esc(subtitle)}</text>` : ""}
${body}
</svg>`;
}

export function messageCard(t: Theme, title: string, message: string, w = 460): string {
  return card({ w, h: 92, t, title, body: `<text class="x" x="${PAD}" y="66">${esc(truncate(message, w - PAD * 2, 13))}</text>` });
}
