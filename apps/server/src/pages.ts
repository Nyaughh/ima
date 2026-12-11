// The two small HTML pages: a profile and the iframe embed. Both are the
// widget on a plain background. The home page is in home.ts.

import { type Params } from "@ima/core";
import { resolveTheme, THEME_PARAMS } from "@ima/themes";

const HTML: Record<string, string> = { "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" };
const esc = (s: unknown) => String(s ?? "").replace(/[&<>"']/g, (c) => HTML[c]!);

const DISPLAY_PARAMS = ["layout", "title", "hide_title", "hide", "max", "range", "width", "interval", ...THEME_PARAMS];

/** The display options in a query string, as attributes for <ima-now>. */
function attrs(q: Params, skip: string[] = []): string {
  return DISPLAY_PARAMS.filter((p) => q[p] !== undefined && !skip.includes(p))
    .map((p) => ` ${p.replace(/_/g, "-")}="${esc(q[p])}"`)
    .join("");
}

const page = (title: string, style: string, body: string) => `<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>${esc(title)}</title>
<style>${style}</style>
</head>
<body>
${body}
</body>
</html>`;

const FONT = `-apple-system, BlinkMacSystemFont, "Segoe UI", "Noto Sans", Helvetica, Arial, sans-serif`;

export function profilePage(handle: string, publicHistory: boolean, q: Params): string {
  const t = resolveTheme(q);
  const bg = t.bg === "none" ? "#ffffff" : t.bg;
  const theme = attrs(q, ["layout", "title", "hide_title", "range", "max"]);
  return page(
    `${handle} · ima`,
    `body{margin:0;background:${bg};font-family:${FONT}}main{max-width:460px;margin:0 auto;padding:72px 20px}h1{margin:0 0 20px;font-size:16px;font-weight:600;color:${t.text}}ima-now{margin-top:12px}`,
    `<main>
<h1>${esc(handle)}</h1>
<ima-now user="${esc(handle)}"${theme}></ima-now>${publicHistory ? `\n<ima-now user="${esc(handle)}" layout="today"${theme}></ima-now>\n<ima-now user="${esc(handle)}" layout="today" range="week"${theme}></ima-now>` : ""}
</main>
<script src="/embed.js"></script>`,
  );
}

/** For <iframe src=".../u/you/widget?theme=cute">, on sites that allow no scripts. */
export function widgetPage(handle: string, q: Params): string {
  return page(`${handle} · ima`, `html,body{margin:0;background:transparent}`, `<ima-now user="${esc(handle)}"${attrs(q)}></ima-now>\n<script src="/embed.js"></script>`);
}

