// Node's (req, res) on one side, the web-standard handler on the other. The
// local server and the deployed function both go through this.

import type { IncomingMessage, ServerResponse } from "node:http";

type Handle = (req: Request) => Promise<Response>;

/** `headers` are added to, or replace, the ones the handler answered with. */
export function nodeListener(handle: Handle, headers: Record<string, string> = {}) {
  return async (req: IncomingMessage, res: ServerResponse): Promise<void> => {
    const chunks: Buffer[] = [];
    for await (const chunk of req) chunks.push(chunk as Buffer);
    const incoming = new Headers();
    for (const [k, v] of Object.entries(req.headers)) if (typeof v === "string") incoming.set(k, v);
    // Behind a proxy the connection is plain HTTP; the proxy says what the visitor used.
    const proto = String(req.headers["x-forwarded-proto"] ?? "http").split(",")[0]!.trim() === "https" ? "https" : "http";
    const hasBody = req.method !== "GET" && req.method !== "HEAD";
    const out = await handle(new Request(new URL(req.url ?? "/", `${proto}://${req.headers.host ?? "localhost"}`), { method: req.method, headers: incoming, body: hasBody ? Buffer.concat(chunks) : undefined }));
    res.writeHead(out.status, { ...Object.fromEntries(out.headers), ...headers });
    res.end(Buffer.from(await out.arrayBuffer()));
  };
}