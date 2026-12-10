// 16x16 line icons, the same set and stroke as kofuda's.
export const ICONS = {
  note: `<path d="M6 12.2V3.4l7-1.6v8.6"/><circle cx="4.2" cy="12.2" r="1.8"/><circle cx="11.2" cy="10.4" r="1.8"/>`,
  game: `<path d="M4.7 4.4h6.6a3.3 3.3 0 0 1 3.2 4.1l-.6 2.4a1.6 1.6 0 0 1-2.8.6L10 10.2H6l-1.1 1.3a1.6 1.6 0 0 1-2.8-.6l-.6-2.4a3.3 3.3 0 0 1 3.2-4.1z"/><path d="M5.3 6.3v2.2M4.2 7.4h2.2M10.7 7.4h.1"/>`,
  window: `<rect x="2" y="2.8" width="12" height="10.4" rx="1.6"/><path d="M2 6h12M4.4 4.4h.1M6.4 4.4h.1"/>`,
  clock: `<circle cx="8" cy="8" r="6"/><path d="M8 4.6V8l2.4 1.6"/>`,
} as const;

export type IconName = keyof typeof ICONS;

/** An icon as an SVG group, for placing inside a card. */
export function iconGroup(name: IconName, x: number, y: number, color: string, size = 16): string {
  return `<g transform="translate(${x} ${y}) scale(${size / 16})" stroke="${color}" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round" fill="none">${ICONS[name]}</g>`;
}

/** An icon as a standalone SVG element, for HTML. Colour comes from `currentColor`. */
export function iconSvg(name: IconName, size = 16): string {
  return `<svg xmlns="http://www.w3.org/2000/svg" width="${size}" height="${size}" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">${ICONS[name]}</svg>`;
}
