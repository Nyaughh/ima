// <ima-now user="you"></ima-now>: the website version of the card. It draws
// the same layouts and themes from the JSON API and keeps itself up to date.
//
//   <script async src="https://your-ima-host/embed.js"></script>
//   <ima-now user="you" theme="cute" layout="compact"></ima-now>

import { createClient, ImaError } from "@ima/client";
import { awayLine, describe, displayOptions, duration, iconSvg, RANGE_TITLES, totalTime, visible, type Activity, type DisplayOptions, type HistoryResponse, type IconName, type NowResponse, type Params } from "@ima/core";
import { resolveTheme, THEME_PARAMS } from "@ima/themes";

const script = document.currentScript as HTMLScriptElement | null;
const HOME = script?.src ? new URL(script.src).origin : location.origin;

const FONT = `-apple-system, BlinkMacSystemFont, "Segoe UI", "Noto Sans", Helvetica, Arial, sans-serif`;
const CSS = `
:host{display:block;font-family:${FONT};text-align:left;line-height:1.3}
.c{box-sizing:border-box;width:100%;background:var(--bg);border:1px solid var(--border);border-radius:var(--radius);padding:19px 23px 17px;color:var(--text)}
.h{display:flex;justify-content:space-between;align-items:baseline;gap:12px;margin:0 0 14px;font-weight:600;font-size:16px;color:var(--title)}
.h span{font-weight:400}
.r{display:flex;gap:8px;margin-top:9px}
.r svg{flex:none;margin-top:2px;color:var(--accent)}
.r.b{align-items:center;gap:12px}
.r.b svg{width:32px;margin:0}
img.p{flex:none;width:32px;height:32px;border-radius:5px;object-fit:cover}
.o img.p{width:24px;height:24px;border-radius:4px}
.r div{min-width:0}
.l,.m,.x{overflow:hidden;text-overflow:ellipsis;white-space:nowrap}
.l{font-weight:600;font-size:15px}
.m{font-size:11.5px;color:var(--muted);margin-top:2px}
.x{font-size:13px}
.o{display:flex;align-items:center;gap:10px;padding:13px 15px}
.o svg{flex:none;color:var(--accent)}
.o.q svg{color:var(--muted)}
.o p{margin:0;min-width:0;font-size:11.5px;color:var(--muted);overflow:hidden;text-overflow:ellipsis;white-space:nowrap}
.o b{font-size:13.5px;font-weight:600;color:var(--text)}
.a{margin-top:12px}
.a div{display:flex;justify-content:space-between;align-items:baseline;gap:12px}
.a .m{flex:none}
.a i{display:block;height:4px;margin-top:5px;border-radius:2px;background:var(--soft)}
.a i i{margin:0;background:var(--accent)}
`;

function el<K extends keyof HTMLElementTagNameMap>(tag: K, cls = "", text = ""): HTMLElementTagNameMap[K] {
  const node = document.createElement(tag);
  if (cls) node.className = cls;
  if (text) node.textContent = text;
  return node;
}

// Icons are the only markup set as HTML, and they are constants.
function icon(name: IconName): Element {
  const holder = el("span");
  holder.innerHTML = iconSvg(name);
  return holder.firstElementChild!;
}

/** The app's icon or the track's cover, when there is one and pictures are on. */
function picture(a: Activity, o: DisplayOptions): HTMLImageElement | null {
  if (!o.pictures || !a.art || !/^https?:\/\//.test(a.art)) return null;
  const img = el("img", "p");
  img.src = a.art;
  img.alt = "";
  img.decoding = "async";
  return img;
}

function heading(text: string, aside = ""): HTMLElement {
  const h = el("div", "h", text);
  if (aside) h.append(el("span", "m", aside));
  return h;
}

function drawNow(data: NowResponse, o: DisplayOptions): HTMLElement {
  const now = Date.now();
  const rows = visible(data.activities, o);

  if (o.layout === "compact") {
    const a = rows[0];
    const box = el("div", a ? "c o" : "c o q");
    const line = el("p");
    if (a) {
      const d = describe(a, now);
      box.append(picture(a, o) ?? icon(d.icon));
      line.append(`${a.background ? "" : d.verb + " "}`, el("b", "", d.primary), d.secondary ? ` · ${d.secondary}` : "");
    } else {
      const away = awayLine(data.lastSeen, now);
      box.append(icon("clock"));
      line.append(el("b", "", "Nothing right now"), away ? ` · ${away}` : "");
    }
    box.append(line);
    return box;
  }

  const box = el("div", "c");
  if (!o.hideTitle) box.append(heading(o.title || "Right Now"));
  if (!rows.length) {
    box.append(el("div", "x", "Nothing right now"));
    const away = awayLine(data.lastSeen, now);
    if (away) box.append(el("div", "m", away));
  }
  // With any picture, every row gets a 32 px square, so the text lines up.
  const big = rows.some((a) => picture(a, o));
  for (const a of rows) {
    const d = describe(a, now);
    const row = el("div", big ? "r b" : "r");
    const text = el("div");
    text.append(el("div", "l", d.primary), el("div", "m", d.secondary));
    row.append(picture(a, o) ?? icon(d.icon), text);
    box.append(row);
  }
  return box;
}

function drawToday(data: HistoryResponse, o: DisplayOptions): HTMLElement {
  const apps = data.apps.filter((a) => !o.hide.includes(a.category)).slice(0, o.max);
  const shown = apps.reduce((sum, a) => sum + a.ms, 0);
  const box = el("div", "c");
  if (!o.hideTitle) box.append(heading(o.title || RANGE_TITLES[data.range], apps.length ? duration(o.hide.length ? shown : data.totalMs) : ""));
  if (!apps.length) box.append(el("div", "x", "Nothing tracked yet"));

  const most = Math.max(...apps.map((a) => a.ms + (a.backgroundMs ?? 0)), 1);
  for (const a of apps) {
    const row = el("div", "a");
    const top = el("div");
    top.append(el("span", "x", a.name), el("span", "m", totalTime(a)));
    const track = el("i");
    const fill = el("i");
    fill.style.width = `${Math.max(1, ((a.ms + (a.backgroundMs ?? 0)) / most) * 100)}%`;
    track.append(fill);
    row.append(top, track);
    box.append(row);
  }
  return box;
}

class ImaNow extends HTMLElement {
  static observedAttributes = ["user", "server", "interval", "layout", "title", "hide-title", "hide", "max", "range", "width", ...THEME_PARAMS.map((p) => p.replace(/_/g, "-"))];

  #root = this.attachShadow({ mode: "open" });
  #body = el("div");
  #style = el("style");
  #timer: ReturnType<typeof setTimeout> | undefined;
  #abort: AbortController | undefined;
  #data: NowResponse | HistoryResponse | null = null;
  #dataFor = "";
  #onVisible = () => {
    if (document.visibilityState === "visible") void this.#refresh();
  };

  connectedCallback(): void {
    this.#root.replaceChildren(this.#style, this.#body);
    document.addEventListener("visibilitychange", this.#onVisible);
    this.#paint();
    void this.#refresh();
  }

  disconnectedCallback(): void {
    document.removeEventListener("visibilitychange", this.#onVisible);
    clearTimeout(this.#timer);
    this.#abort?.abort();
  }

  attributeChangedCallback(): void {
    if (!this.isConnected) return;
    this.#paint();
    if (this.#source() !== this.#dataFor) void this.#refresh();
  }

  #params(): Params {
    const q: Params = {};
    for (const { name, value } of this.attributes) q[name.replace(/-/g, "_")] = value;
    return q;
  }

  /** What the current attributes ask the server for. */
  #source(): string {
    const o = displayOptions(this.#params());
    return [this.getAttribute("server") || HOME, this.getAttribute("user") || "", o.layout === "today" ? o.range : "now"].join("|");
  }

  #paint(message = ""): void {
    const q = this.#params();
    const t = resolveTheme(q);
    const o = displayOptions(q);
    const vars = `--bg:${t.bg === "none" ? "transparent" : t.bg};--border:${t.hideBorder ? "transparent" : t.border};--title:${t.title};--text:${t.text};--muted:${t.muted};--accent:${t.accent};--soft:${t.soft};--radius:${t.radius}px`;
    this.#style.textContent = `${CSS}:host{max-width:${o.width}px;${vars}}`;

    const data = this.#dataFor === this.#source() ? this.#data : null;
    if (!data) {
      // Nothing is drawn until there is something to say, so a page never
      // shows a placeholder flash; a failure with no data says why.
      this.#body.replaceChildren(...(message ? [Object.assign(el("div", "c"), { textContent: message })] : []));
      return;
    }
    this.#body.replaceChildren("apps" in data ? drawToday(data, o) : drawNow(data, o));
  }

  async #refresh(): Promise<void> {
    clearTimeout(this.#timer);
    this.#abort?.abort();
    const user = this.getAttribute("user");
    if (!user || !this.isConnected) return;

    const o = displayOptions(this.#params());
    const source = this.#source();
    const client = createClient(this.getAttribute("server") || HOME);
    const abort = (this.#abort = new AbortController());
    let message = "";
    try {
      this.#data = o.layout === "today" ? await client.history(user, o.range, abort.signal) : await client.now(user, abort.signal);
      this.#dataFor = source;
    } catch (err) {
      if (abort.signal.aborted) return;
      // Keep showing the last good answer through a blip.
      if (err instanceof ImaError && err.status < 500) {
        this.#data = null;
        message = err.message;
      }
    }
    this.#paint(message);

    // Hidden tabs do not poll; coming back to the tab refreshes at once.
    const fallback = o.layout === "today" ? 60 : 10;
    const every = Math.max(5, Number(this.getAttribute("interval")) || fallback);
    if (document.visibilityState === "visible") this.#timer = setTimeout(() => void this.#refresh(), every * 1000);
  }
}

if (!customElements.get("ima-now")) customElements.define("ima-now", ImaNow);
