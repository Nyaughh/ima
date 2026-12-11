import { useCallback, useEffect, useMemo, useState } from 'react';
import {
  AppState,
  BackHandler,
  FlatList,
  Linking,
  PermissionsAndroid,
  Pressable,
  ScrollView,
  StatusBar as NativeStatusBar,
  StyleSheet,
  Switch,
  Text,
  TextInput,
  useColorScheme,
  View,
} from 'react-native';
import { StatusBar } from 'expo-status-bar';
import { describe, HANDLE } from '@ima/core';
import { THEMES, type Palette } from '@ima/themes';

import { tracker, type Config, type InstalledApp, type TrackerState } from './modules/ima-tracker';

function useTracker(): TrackerState {
  const [state, setState] = useState(tracker.state);
  useEffect(() => {
    const refresh = () => setState(tracker.state());
    const stop = tracker.onChange(refresh);
    const focus = AppState.addEventListener('change', (next) => next === 'active' && refresh());
    return () => {
      stop();
      focus.remove();
    };
  }, []);
  return state;
}

/** Re-renders now and then while something is live, so "for 12 min" stays true. */
function useNow(running: boolean): number {
  const [now, setNow] = useState(Date.now);
  useEffect(() => {
    setNow(Date.now());
    if (!running) return;
    const timer = setInterval(() => setNow(Date.now()), 30_000);
    return () => clearInterval(timer);
  }, [running]);
  return now;
}

/** The public instance, for people who do not run their own. */
const PUBLIC_SERVER = 'https://ima.lh3k.dev';

export default function App() {
  const dark = useColorScheme() === 'dark';
  const c = THEMES[dark ? 'cute-dark' : 'cute'];
  const s = useMemo(() => styles(c), [c]);
  const state = useTracker();
  const [picking, setPicking] = useState(false);

  useEffect(() => {
    if (!picking) return;
    const back = BackHandler.addEventListener('hardwareBackPress', () => {
      setPicking(false);
      return true;
    });
    return () => back.remove();
  }, [picking]);

  return (
    <View style={s.screen}>
      <StatusBar style={dark ? 'light' : 'dark'} />
      {!state.registered ? (
        <Connect s={s} c={c} state={state} />
      ) : picking ? (
        <Exclusions s={s} c={c} config={state.config} onDone={() => setPicking(false)} />
      ) : (
        <Settings s={s} c={c} state={state} onPick={() => setPicking(true)} />
      )}
    </View>
  );
}

type Styles = ReturnType<typeof styles>;
type Shared = { s: Styles; c: Palette };

function Connect({ s, c, state }: Shared & { state: TrackerState }) {
  const { device } = state;
  const [server, setServer] = useState(PUBLIC_SERVER);
  const [handle, setHandle] = useState('');
  const [name, setName] = useState(device);
  const [code, setCode] = useState('');
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState('');

  const ready = /^https?:\/\/\S+$/.test(server.trim()) && HANDLE.test(handle.trim().toLowerCase());

  const connect = async () => {
    setBusy(true);
    setError('');
    try {
      await tracker.connect(server, handle, name, code);
    } catch (e) {
      setError(e instanceof Error ? e.message : 'It did not work');
    } finally {
      setBusy(false);
    }
  };

  const field = { placeholderTextColor: c.muted, autoCapitalize: 'none', autoCorrect: false, style: s.input } as const;
  return (
    <ScrollView contentContainerStyle={s.page} keyboardShouldPersistTaps="handled">
      <Text style={s.title}>ima</Text>
      <Text style={s.heading}>Connect</Text>
      <View style={s.group}>
        <TextInput {...field} value={server} onChangeText={setServer} placeholder="Server address" keyboardType="url" accessibilityLabel="Server address" />
        <View style={s.line} />
        <TextInput {...field} value={handle} onChangeText={setHandle} placeholder="Handle" accessibilityLabel="Handle" />
        <View style={s.line} />
        <TextInput {...field} value={name} onChangeText={setName} placeholder="Device name" autoCapitalize="words" accessibilityLabel="Device name" />
        <View style={s.line} />
        <TextInput {...field} value={code} onChangeText={setCode} placeholder="Pairing or invite code, if you have one" autoCapitalize="characters" accessibilityLabel="Pairing or invite code" />
      </View>
      {error ? <Text style={s.error}>{error}</Text> : null}
      <Pressable style={[s.button, (!ready || busy) && s.off]} disabled={!ready || busy} onPress={connect} accessibilityRole="button">
        <Text style={s.buttonText}>{busy ? 'Connecting' : 'Connect'}</Text>
      </Pressable>
      <About s={s} c={c} state={state} />
    </ScrollView>
  );
}

function Settings({ s, c, state, onPick }: Shared & { state: TrackerState; onPick: () => void }) {
  const { config, access, live } = state;
  const now = useNow(live.length > 0);
  const [code, setCode] = useState('');
  const set = useCallback((change: Partial<Config>) => tracker.setConfig({ ...config, ...change }), [config]);
  const category = (name: keyof Config['categories']) => (on: boolean) => set({ categories: { ...config.categories, [name]: on } });

  const status = config.paused ? 'Paused' : state.link === 1 ? 'Cannot reach the server' : !state.running ? 'Off' : live.length ? 'Sharing' : 'Nothing to share right now';
  const page = `${config.server}/u/${config.handle}`;

  const allowNotifications = async () => {
    const answer = await PermissionsAndroid.request('android.permission.POST_NOTIFICATIONS');
    if (answer === PermissionsAndroid.RESULTS.NEVER_ASK_AGAIN) tracker.openSettings('app');
  };

  const pair = async () => {
    try {
      setCode(await tracker.pairingCode());
    } catch (e) {
      setCode(e instanceof Error ? e.message : 'It did not work');
    }
  };

  const toggles = { c, s };
  return (
    <ScrollView contentContainerStyle={s.page}>
      <Text style={s.title}>ima</Text>

      <Text style={s.heading}>Now</Text>
      <View style={s.group}>
        {live.length === 0 ? (
          <Row s={s} label={status} />
        ) : (
          live.map((a, i) => {
            const d = describe(a, now);
            return (
              <View key={a.id}>
                {i > 0 ? <View style={s.line} /> : null}
                <Row s={s} label={`${d.verb} ${d.primary}`} detail={d.secondary} />
              </View>
            );
          })
        )}
      </View>

      <Text style={s.heading}>Track</Text>
      <View style={s.group}>
        <Toggle {...toggles} label="Music" value={config.categories.music} onChange={category('music')} />
        <View style={s.line} />
        <Toggle {...toggles} label="Apps" value={config.categories.apps} onChange={category('apps')} />
        <View style={s.line} />
        <Toggle {...toggles} label="Games" value={config.categories.games} onChange={category('games')} />
        <View style={s.line} />
        <Row s={s} label="Leave out apps" value={config.exclude.length ? String(config.exclude.length) : 'None'} onPress={onPick} />
        <View style={s.line} />
        <Toggle {...toggles} label="Pause everything" value={config.paused} onChange={(paused) => set({ paused })} />
      </View>

      <Text style={s.heading}>Access</Text>
      <View style={s.group}>
        <Row s={s} label="Usage access" detail="For apps and games" value={access.usage ? 'On' : 'Allow'} onPress={access.usage ? undefined : () => tracker.openSettings('usage')} />
        <View style={s.line} />
        <Row s={s} label="Notification access" detail="For music" value={access.media ? 'On' : 'Allow'} onPress={access.media ? undefined : () => tracker.openSettings('media')} />
        <View style={s.line} />
        <Row s={s} label="Notifications" value={access.notifications ? 'On' : 'Allow'} onPress={access.notifications ? undefined : allowNotifications} />
      </View>

      <Text style={s.heading}>Profile</Text>
      <View style={s.group}>
        <Row s={s} label={config.handle} detail={page.replace(/^https?:\/\//, '')} value="Open" onPress={() => Linking.openURL(page)} />
        <View style={s.line} />
        <Toggle {...toggles} label="Public history" value={config.public_history} onChange={(public_history) => set({ public_history })} />
        <View style={s.line} />
        <Row s={s} label="Add a device" value={code || 'Get a code'} onPress={pair} />
        <View style={s.line} />
        <Row s={s} label="Disconnect this device" onPress={() => tracker.disconnect()} />
      </View>
      <About s={s} c={c} state={state} />
    </ScrollView>
  );
}

/** The version, the update that is waiting if there is one, and whether updates install themselves. */
function About({ s, c, state }: Shared & { state: TrackerState }) {
  const { config, update } = state;
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState('');

  const install = async () => {
    setBusy(true);
    setError('');
    try {
      await tracker.update();
    } catch (e) {
      setError(e instanceof Error ? e.message : 'It did not work');
    } finally {
      setBusy(false);
    }
  };

  return (
    <>
      <Text style={s.heading}>App</Text>
      <View style={s.group}>
        <Row s={s} label="Version" value={update.current} />
        {update.available ? (
          <>
            <View style={s.line} />
            <Row s={s} label={`Version ${update.available}`} value={busy ? 'Getting it' : 'Install'} onPress={busy ? undefined : install} />
          </>
        ) : null}
        <View style={s.line} />
        <Toggle s={s} c={c} label="Update automatically" value={config.auto_update} onChange={(auto_update) => tracker.setConfig({ ...config, auto_update })} />
      </View>
      {error ? <Text style={s.error}>{error}</Text> : null}
    </>
  );
}

function Exclusions({ s, c, config, onDone }: Shared & { config: Config; onDone: () => void }) {
  const [apps, setApps] = useState<InstalledApp[]>([]);
  const [query, setQuery] = useState('');
  useEffect(() => {
    tracker.apps().then(setApps, () => setApps([]));
  }, []);

  const left = useMemo(() => new Set(config.exclude.map((id) => id.toLowerCase())), [config.exclude]);
  const shown = useMemo(() => {
    const q = query.trim().toLowerCase();
    return q ? apps.filter((a) => a.name.toLowerCase().includes(q)) : apps;
  }, [apps, query]);

  const toggle = (id: string, track: boolean) =>
    tracker.setConfig({ ...config, exclude: track ? config.exclude.filter((x) => x.toLowerCase() !== id.toLowerCase()) : [...config.exclude, id] });

  return (
    <View style={s.fill}>
      <View style={s.bar}>
        <Text style={s.title}>Leave out apps</Text>
        <Pressable onPress={onDone} hitSlop={12} accessibilityRole="button">
          <Text style={s.link}>Done</Text>
        </Pressable>
      </View>
      <View style={[s.group, s.search]}>
        <TextInput style={s.input} value={query} onChangeText={setQuery} placeholder="Search" placeholderTextColor={c.muted} autoCapitalize="none" autoCorrect={false} accessibilityLabel="Search apps" />
      </View>
      <FlatList
        data={shown}
        keyExtractor={(a) => a.id}
        contentContainerStyle={s.list}
        keyboardShouldPersistTaps="handled"
        ItemSeparatorComponent={() => <View style={s.line} />}
        renderItem={({ item }) => <Toggle s={s} c={c} label={item.name} value={!left.has(item.id.toLowerCase())} onChange={(on) => toggle(item.id, on)} />}
      />
    </View>
  );
}

function Row({ s, label, detail, value, onPress }: { s: Styles; label: string; detail?: string; value?: string; onPress?: () => void }) {
  const body = (
    <View style={s.row}>
      <View style={s.fill}>
        <Text style={s.label} numberOfLines={1}>
          {label}
        </Text>
        {detail ? (
          <Text style={s.detail} numberOfLines={1}>
            {detail}
          </Text>
        ) : null}
      </View>
      {value ? <Text style={onPress ? s.link : s.value}>{value}</Text> : null}
    </View>
  );
  return onPress ? (
    <Pressable onPress={onPress} accessibilityRole="button">
      {body}
    </Pressable>
  ) : (
    body
  );
}

function Toggle({ s, c, label, value, onChange }: Shared & { label: string; value: boolean; onChange: (on: boolean) => void }) {
  return (
    <View style={s.row}>
      <Text style={[s.label, s.fill]} numberOfLines={1}>
        {label}
      </Text>
      <Switch value={value} onValueChange={onChange} trackColor={{ false: c.border, true: c.accent }} thumbColor={c.bg} accessibilityLabel={label} />
    </View>
  );
}

const styles = (c: Palette) =>
  StyleSheet.create({
    screen: { flex: 1, backgroundColor: c.bg, paddingTop: NativeStatusBar.currentHeight ?? 24 },
    fill: { flex: 1 },
    page: { paddingHorizontal: 20, paddingTop: 20, paddingBottom: 64 },
    bar: { flexDirection: 'row', alignItems: 'baseline', justifyContent: 'space-between', paddingHorizontal: 20, paddingTop: 20 },
    list: { marginHorizontal: 20, paddingBottom: 64 },
    search: { marginHorizontal: 20, marginTop: 16, marginBottom: 8 },
    title: { fontSize: 22, fontWeight: '600', color: c.title },
    heading: { fontSize: 13, fontWeight: '600', color: c.muted, marginTop: 28, marginBottom: 8 },
    group: { borderWidth: StyleSheet.hairlineWidth * 2, borderColor: c.border, borderRadius: 10, backgroundColor: c.bg },
    line: { height: StyleSheet.hairlineWidth * 2, backgroundColor: c.border },
    row: { minHeight: 52, flexDirection: 'row', alignItems: 'center', paddingHorizontal: 14, paddingVertical: 8, gap: 12 },
    label: { fontSize: 16, color: c.text },
    detail: { fontSize: 13, color: c.muted, marginTop: 2 },
    value: { fontSize: 15, color: c.muted },
    link: { fontSize: 15, fontWeight: '600', color: c.title },
    input: { minHeight: 52, paddingHorizontal: 14, fontSize: 16, color: c.text },
    error: { fontSize: 14, color: c.title, marginTop: 12 },
    button: { marginTop: 20, minHeight: 48, borderRadius: 10, backgroundColor: c.accent, alignItems: 'center', justifyContent: 'center' },
    buttonText: { fontSize: 16, fontWeight: '600', color: c.bg },
    off: { opacity: 0.45 },
  });
