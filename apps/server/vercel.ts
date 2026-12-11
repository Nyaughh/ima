// The deployed function: the same handler as the local server, with the
// widget script built in. scripts/build-vercel.mjs bundles this file.

import { handlerFromEnv } from "./src/env.ts";
import { nodeListener } from "./src/node.ts";

/** The built widget, put here by the bundler. */
declare const IMA_EMBED: string;

export default nodeListener(handlerFromEnv({ embed: () => IMA_EMBED }));