import { NativeModule, requireNativeModule } from 'expo';
import type { Activity } from '@ima/core';

/** The settings, in the same shape as the desktop tracker's config.json. */
export type Config = {
  server: string;
  handle: string;
  paused: boolean;
  categories: { music: boolean; apps: boolean; games: boolean };
  window_titles: boolean;
  background: boolean;
  exclude: string[];
  games: string[];
  not_games: string[];
  idle_minutes: number;
  public_history: boolean;
  auto_update: boolean;
};

export type TrackerState = {
  config: Config;
  /** Connected to a handle, with a key on this device. */
  registered: boolean;
  /** The tracker service is alive. It is not while paused or with every category off. */
  running: boolean;
  /** 0 fine, 1 the server cannot be reached, 2 not connected. */
  link: 0 | 1 | 2;
  live: Activity[];
  access: { usage: boolean; media: boolean; notifications: boolean };
  device: string;
  /** The build without music (ima-basic.apk), which Play Protect does not block. */
  basic: boolean;
  /** This version, and a newer one when there is one to install. */
  update: { current: string; available: string | null };
};

export type InstalledApp = { id: string; name: string };

declare class ImaTrackerModule extends NativeModule<{ onChange: () => void }> {
  getState(): string;
  setConfig(json: string): void;
  connect(server: string, handle: string, invite: string, pair: string): Promise<boolean>;
  pairingCode(): Promise<string>;
  update(): Promise<void>;
  disconnect(): void;
  forget(): Promise<void>;
  check(): Promise<boolean>;
  apps(): Promise<string>;
  openSettings(which: 'usage' | 'media' | 'app'): void;
}

const native = requireNativeModule<ImaTrackerModule>('ImaTracker');

/** The reason alone, without the wrapping the bridge puts around a rejection. */
async function plain<T>(call: Promise<T>): Promise<T> {
  try {
    return await call;
  } catch (e) {
    const message = e instanceof Error ? e.message : '';
    throw new Error(message.split('Caused by: ').pop()?.trim() || 'It did not work');
  }
}

export const tracker = {
  state(): TrackerState {
    const s = JSON.parse(native.getState());
    // The device leaves out what a session does not have; the shared type has it as null.
    s.live = s.live.map((a: Activity) => ({ ...a, title: a.title ?? null, detail: a.detail ?? null }));
    return s;
  },
  setConfig: (config: Config) => native.setConfig(JSON.stringify(config)),
  /** Claims a name, or joins one with a code from another device. Answers whether the name is new. */
  connect: (server: string, handle: string, codes: { invite?: string; pair?: string } = {}) => plain(native.connect(server, handle, codes.invite ?? '', codes.pair ?? '')),
  pairingCode: () => plain(native.pairingCode()),
  /** Looks for a newer release and installs it; Android may ask to confirm. */
  update: () => plain(native.update()),
  disconnect: () => native.disconnect(),
  /** Deletes the name on the server, with everything kept for it, and signs this phone out. */
  forget: () => plain(native.forget()),
  /** False, and the phone signed out, when its name no longer exists on the server. */
  check: () => plain(native.check()),
  apps: async (): Promise<InstalledApp[]> => JSON.parse(await native.apps()),
  openSettings: (which: 'usage' | 'media' | 'app') => native.openSettings(which),
  /** Calls back whenever the state may have changed. Returns how to stop. */
  onChange(listener: () => void): () => void {
    const subscription = native.addListener('onChange', listener);
    return () => subscription.remove();
  },
};
