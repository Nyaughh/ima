// The same seven-colour themes as kofuda, so an ima card sits next to a kofuda
// card without looking like a stranger. `title` is the heading, `accent` is
// icons and bars, `soft` is the quiet fill behind them.

export interface Palette {
  bg: string;
  border: string;
  title: string;
  text: string;
  muted: string;
  accent: string;
  soft: string;
}

export interface Theme extends Palette {
  radius: number;
  hideBorder: boolean;
}

export const THEMES: Record<string, Palette> = {
  light: { bg: "#ffffff", border: "#d1d9e0", title: "#0969da", text: "#1f2328", muted: "#59636e", accent: "#0969da", soft: "#eff2f5" },
  dark: { bg: "#0d1117", border: "#30363d", title: "#58a6ff", text: "#e6edf3", muted: "#8b949e", accent: "#58a6ff", soft: "#21262d" },
  cute: { bg: "#fff8fa", border: "#f5d0dc", title: "#e2588c", text: "#5b3f4a", muted: "#a88593", accent: "#f078a6", soft: "#fbe3ec" },
  "cute-dark": { bg: "#1e161a", border: "#3b2831", title: "#ff79c6", text: "#e4dde1", muted: "#a3959c", accent: "#ff69b4", soft: "#33232b" },
  matcha: { bg: "#f9fbf4", border: "#d5e2bd", title: "#5a8528", text: "#47513a", muted: "#8a9678", accent: "#7fae45", soft: "#e8f0d8" },
  lavender: { bg: "#faf8ff", border: "#dcd2f5", title: "#7c55d6", text: "#4b4366", muted: "#9289ad", accent: "#9a78e6", soft: "#ebe4fb" },
  omni: { bg: "#191622", border: "#41414d", title: "#ff79c6", text: "#e1e1e6", muted: "#9a98a8", accent: "#e7de79", soft: "#2a2636" },
  dracula: { bg: "#282a36", border: "#44475a", title: "#ff79c6", text: "#f8f8f2", muted: "#9aa0c0", accent: "#bd93f9", soft: "#383a4a" },
  tokyonight: { bg: "#1a1b27", border: "#2f3549", title: "#70a5fd", text: "#c0caf5", muted: "#7982a9", accent: "#bf91f3", soft: "#24283b" },
  catppuccin: { bg: "#1e1e2e", border: "#45475a", title: "#cba6f7", text: "#cdd6f4", muted: "#9399b2", accent: "#f5c2e7", soft: "#313244" },
  latte: { bg: "#eff1f5", border: "#ccd0da", title: "#8839ef", text: "#4c4f69", muted: "#7c7f93", accent: "#ea76cb", soft: "#dce0e8" },
  nord: { bg: "#2e3440", border: "#434c5e", title: "#88c0d0", text: "#e5e9f0", muted: "#9aa5b8", accent: "#81a1c1", soft: "#3b4252" },
  gruvbox: { bg: "#282828", border: "#504945", title: "#fabd2f", text: "#ebdbb2", muted: "#a89984", accent: "#fe8019", soft: "#3c3836" },
  rosepine: { bg: "#191724", border: "#403d52", title: "#ebbcba", text: "#e0def4", muted: "#908caa", accent: "#c4a7e7", soft: "#26233a" },
};

const HEX = /^([0-9a-f]{3}|[0-9a-f]{4}|[0-9a-f]{6}|[0-9a-f]{8})$/i;
const hex = (v: unknown) => (typeof v === "string" && HEX.test(v) ? `#${v}` : null);

const OVERRIDES: [param: string, key: keyof Palette][] = [
  ["title_color", "title"],
  ["text_color", "text"],
  ["muted_color", "muted"],
  ["accent", "accent"],
  ["border_color", "border"],
  ["soft_color", "soft"],
];

/** The parameters `resolveTheme` reads, for callers that copy them around. */
export const THEME_PARAMS = ["theme", "bg", "radius", "hide_border", ...OVERRIDES.map(([p]) => p)];

/** A named theme with any colours overridden, e.g. `?theme=cute&accent=ff6699`. */
export function resolveTheme(q: Record<string, string | undefined> = {}): Theme {
  const t: Theme = { radius: 8, hideBorder: false, ...(THEMES[q.theme ?? ""] ?? THEMES.light) };

  if (q.bg === "transparent") t.bg = "none";
  else if (hex(q.bg)) t.bg = hex(q.bg)!;
  for (const [param, key] of OVERRIDES) {
    const c = hex(q[param]);
    if (c) t[key] = c;
  }
  if (q.radius !== undefined && /^\d{1,2}$/.test(q.radius)) t.radius = Math.min(40, Number(q.radius));
  t.hideBorder = q.hide_border === "1" || q.hide_border === "true";
  return t;
}
