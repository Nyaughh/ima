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
  Alert,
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
  // Set when the server says this phone's name is gone (deleted from another device).
  const [gone, setGone] = useState(false);
  const registered = state.registered;
  useEffect(() => {
    if (!registered) return;
    const look = () => tracker.check().then((ok) => !ok && setGone(true), () => {});
    look();
    const sub = AppState.addEventListener('change', (now) => now === 'active' && look());
    return () => sub.remove();
  }, [registered]);
  // Set when a name is picked here, so the first-run steps follow; `created` is false when the phone joined a name.
  const [firstRun, setFirstRun] = useState<{ created: boolean } | null>(null);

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
        <Welcome s={s} c={c} state={state} gone={gone} onConnected={(created) => (setGone(false), setFirstRun({ created }))} />
      ) : firstRun ? (
        <FirstRun s={s} c={c} state={state} created={firstRun.created} onDone={() => setFirstRun(null)} />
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

const shown = (address: string) => address.replace(/^https?:\/\//, '');

/** The first screen: pick a name, or add this phone to one. */
function Welcome({ s, c, state, gone, onConnected }: Shared & { state: TrackerState; gone: boolean; onConnected: (created: boolean) => void }) {
  const [joining, setJoining] = useState(false);
  const [other, setOther] = useState(false);
  const [server, setServer] = useState(PUBLIC_SERVER);
  const [handle, setHandle] = useState('');
  const [pair, setPair] = useState('');
  const [invite, setInvite] = useState('');
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState('');

  const name = handle.trim().toLowerCase();
  const address = other ? server.trim() : PUBLIC_SERVER;
  const ready = /^https?:\/\/\S+$/.test(address) && name.length > 0 && (!joining || pair.trim().length > 0);

  const connect = async () => {
    if (!HANDLE.test(name)) {
      setError('A name is 2 to 24 letters, numbers, dashes or underscores.');
      return;
    }
    setBusy(true);
    setError('');
    try {
      onConnected(await tracker.connect(address, name, joining ? { pair } : { invite }));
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
      <Text style={s.body}>{joining ? 'Add this phone to a name you already have.' : 'Show what you are doing right now.'}</Text>
      {gone ? <Text style={s.hint}>This phone's name was deleted, or the phone was removed from it. Pick a name to start again.</Text> : null}

      <Text style={s.heading}>{joining ? 'Your name' : 'Pick a name'}</Text>
      <View style={s.group}>
        <TextInput {...field} value={handle} onChangeText={setHandle} placeholder="yourname" maxLength={24} accessibilityLabel={joining ? 'Your name' : 'Pick a name'} />
        {joining ? (
          <>
            <View style={s.line} />
            <TextInput {...field} value={pair} onChangeText={setPair} placeholder="Code from your other device" autoCapitalize="characters" maxLength={12} accessibilityLabel="Code from your other device" />
          </>
        ) : null}
        {other ? (
          <>
            <View style={s.line} />
            <TextInput {...field} value={server} onChangeText={setServer} placeholder="Server address" keyboardType="url" accessibilityLabel="Server address" />
            {joining ? null : (
              <>
                <View style={s.line} />
                <TextInput {...field} value={invite} onChangeText={setInvite} placeholder="Invite code, if the server asks for one" accessibilityLabel="Invite code" />
              </>
            )}
          </>
        ) : null}
      </View>
      <Text style={s.hint}>{joining ? 'On the other device, open ima and choose Add a device.' : `Your page will be ${shown(address)}/u/${HANDLE.test(name) ? name : 'yourname'}`}</Text>
      {error ? <Text style={s.error}>{error}</Text> : null}
      <Pressable style={[s.button, (!ready || busy) && s.off]} disabled={!ready || busy} onPress={connect} accessibilityRole="button">
        <Text style={s.buttonText}>{joining ? (busy ? 'Adding' : 'Add this phone') : busy ? 'Setting up' : 'Continue'}</Text>
      </Pressable>
      <Pressable style={s.below} onPress={() => (setJoining(!joining), setError(''))} hitSlop={12} accessibilityRole="button">
        <Text style={s.link}>{joining ? 'Pick a new name instead' : 'I already use ima on another device'}</Text>
      </Pressable>
      {other ? null : (
        <Pressable style={s.below} onPress={() => setOther(true)} hitSlop={12} accessibilityRole="button">
          <Text style={s.value}>Use another server</Text>
        </Pressable>
      )}
      <About s={s} c={c} state={state} />
    </ScrollView>
  );
}

type Access = 'media' | 'usage' | 'notifications';

/** Said where the music switch would be, in the build without music. */
const BASIC = 'This is ima basic, which cannot show music. Google blocks the full app in some countries when it is downloaded from a browser.';

/** After a name is picked: what to share, then each thing Android has to be asked for, one screen each. */
function FirstRun({ s, c, state, created, onDone }: Shared & { state: TrackerState; created: boolean; onDone: () => void }) {
  const { config, access } = state;
  const [chosen, setChosen] = useState(false);
  const [later, setLater] = useState<Access[]>([]);
  const set = (change: Partial<Config>) => tracker.setConfig({ ...config, ...change });
  const category = (name: keyof Config['categories']) => (on: boolean) => set({ categories: { ...config.categories, [name]: on } });

  // The next thing to ask for: only what the choices need, and never twice.
  const wanted: Access[] = [];
  if (config.categories.music && !access.media && !state.basic) wanted.push('media');
  if ((config.categories.apps || config.categories.games) && !access.usage) wanted.push('usage');
  if (!access.notifications) wanted.push('notifications');
  const ask = chosen ? wanted.find((a) => !later.includes(a)) : undefined;

  useEffect(() => {
    const back = BackHandler.addEventListener('hardwareBackPress', () => {
      if (!chosen) return false;
      if (later.length) setLater(later.slice(0, -1));
      else setChosen(false);
      return true;
    });
    return () => back.remove();
  }, [chosen, later]);

  const allowNotifications = async () => {
    const answer = await PermissionsAndroid.request('android.permission.POST_NOTIFICATIONS');
    if (answer !== PermissionsAndroid.RESULTS.GRANTED) setLater([...later, 'notifications']);
  };

  const toggles = { c, s };
  const page = `${config.server}/u/${config.handle}`;
  const step = (heading: string, body: string[], action: string, onPress: () => void, skip?: () => void, extra?: React.ReactNode) => (
    <ScrollView contentContainerStyle={s.page}>
      <Text style={s.title}>ima</Text>
      <Text style={s.heading}>{heading}</Text>
      {extra}
      {body.map((text) => (
        <Text key={text} style={s.body}>
          {text}
        </Text>
      ))}
      <Pressable style={s.button} onPress={onPress} accessibilityRole="button">
        <Text style={s.buttonText}>{action}</Text>
      </Pressable>
      {skip ? (
        <Pressable style={s.below} onPress={skip} hitSlop={12} accessibilityRole="button">
          <Text style={s.link}>Not now</Text>
        </Pressable>
      ) : null}
    </ScrollView>
  );

  if (!chosen) {
    return step(
      'Share',
      ['You can change any of this later, and leave single apps out.'],
      'Continue',
      () => setChosen(true),
      undefined,
      <>
        <View style={s.group}>
          {state.basic ? <Row s={s} label="Music" detail={BASIC} /> : <Toggle {...toggles} label="Music I am listening to" value={config.categories.music} onChange={category('music')} />}
          <View style={s.line} />
          <Toggle {...toggles} label="The app I have open" value={config.categories.apps} onChange={category('apps')} />
          <View style={s.line} />
          <Toggle {...toggles} label="The game I am playing" value={config.categories.games} onChange={category('games')} />
        </View>
        {created ? (
          <View style={[s.group, s.apart]}>
            <Toggle {...toggles} label="Let anyone see my totals" value={config.public_history} onChange={(public_history) => set({ public_history })} />
          </View>
        ) : null}
      </>,
    );
  }
  const skip = (what: Access) => () => setLater([...later, what]);
  if (ask === 'media') {
    return step(
      'Music',
      [
        'To show the song you are playing, ima reads the now playing notice your music app puts up. Android calls this notification access.',
        'Android will warn that this lets ima read every notification. ima reads only the one for the song, and keeps nothing else.',
        'On the next screen, tap ima, switch it on and allow it, then come back.',
      ],
      'Open settings',
      () => tracker.openSettings('media'),
      skip('media'),
    );
  }
  if (ask === 'usage') {
    return step(
      'Apps and games',
      [
        'To show which app or game is open, ima needs what Android calls usage access.',
        'It sees which app is in front, never what you do in it. On the next screen, tap ima, switch it on, then come back.',
      ],
      'Open settings',
      () => tracker.openSettings('usage'),
      skip('usage'),
    );
  }
  if (ask === 'notifications') {
    return step('A small notice', ['While ima is sharing, Android shows a small notice, so you always know it is on. Allow notifications to see it.'], 'Allow', allowNotifications, skip('notifications'));
  }
  return step(
    'You are set',
    ['Close ima and it keeps going. Open it any time to pause it or to change what is shared.'],
    'Done',
    onDone,
    undefined,
    <View style={s.group}>
      <Row s={s} label={config.handle} detail={shown(page)} value="Open" onPress={() => Linking.openURL(page)} />
    </View>,
  );
}
function Settings({ s, c, state, onPick }: Shared & { state: TrackerState; onPick: () => void }) {
  const { config, access, live } = state;
  const now = useNow(live.length > 0);
  const [code, setCode] = useState('');
  const [codeProblem, setCodeProblem] = useState('');
  const set = useCallback((change: Partial<Config>) => tracker.setConfig({ ...config, ...change }), [config]);
  const category = (name: keyof Config['categories']) => (on: boolean) => set({ categories: { ...config.categories, [name]: on } });

  const status = config.paused ? 'Paused' : state.link === 1 ? 'Cannot reach ima right now' : !state.running ? 'Off' : live.length ? 'Sharing' : !access.usage && (config.categories.apps || config.categories.games) ? 'Allow usage access below' : 'Waiting for another app';
  const page = `${config.server}/u/${config.handle}`;

  const allowNotifications = async () => {
    const answer = await PermissionsAndroid.request('android.permission.POST_NOTIFICATIONS');
    if (answer === PermissionsAndroid.RESULTS.NEVER_ASK_AGAIN) tracker.openSettings('app');
  };

  const pair = async () => {
    setCodeProblem('');
    try {
      setCode(await tracker.pairingCode());
    } catch (e) {
      setCode('');
      setCodeProblem(e instanceof Error ? e.message : 'It did not work');
    }
  };

  const askToForget = () =>
    Alert.alert(
      `Delete ${config.handle}?`,
      'This deletes your name, your page and everything ima has kept for it, on every device. Your other devices stop sharing, and anyone may pick the name afterwards.\n\nThis cannot be undone.',
      [
        { text: 'Cancel', style: 'cancel' },
        {
          text: 'Delete',
          style: 'destructive',
          onPress: async () => {
            setCodeProblem('');
            try {
              await tracker.forget();
            } catch (e) {
              setCodeProblem(e instanceof Error ? e.message : 'It did not work');
            }
          },
        },
      ],
    );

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
                <Row s={s} label={a.background ? d.primary : `${d.verb} ${d.primary}`} detail={d.secondary} />
              </View>
            );
          })
        )}
      </View>

      <Text style={s.heading}>Track</Text>
      <View style={s.group}>
        {state.basic ? <Row s={s} label="Music" detail={BASIC} /> : <Toggle {...toggles} label="Music" value={config.categories.music} onChange={category('music')} />}
        <View style={s.line} />
        <Toggle {...toggles} label="Apps" value={config.categories.apps} onChange={category('apps')} />
        <View style={s.line} />
        <Toggle {...toggles} label="Games" value={config.categories.games} onChange={category('games')} />
        <View style={s.line} />
        <Toggle {...toggles} label="Background apps" value={config.background} onChange={(background) => set({ background })} />
        <View style={s.line} />
        <Row s={s} label="Leave out apps" value={config.exclude.length ? String(config.exclude.length) : 'None'} onPress={onPick} />
        <View style={s.line} />
        <Toggle {...toggles} label="Pause everything" value={config.paused} onChange={(paused) => set({ paused })} />
      </View>

      <Text style={s.heading}>Access</Text>
      <View style={s.group}>
        <Row s={s} label="Usage access" detail={config.background ? 'Includes ongoing app services while unlocked' : 'For apps and games'} value={access.usage ? 'On' : 'Allow'} onPress={access.usage ? undefined : () => tracker.openSettings('usage')} />
        <View style={s.line} />
        {state.basic ? null : (
          <>
            <Row s={s} label="Notification access" detail="For music" value={access.media ? 'On' : 'Allow'} onPress={access.media ? undefined : () => tracker.openSettings('media')} />
            <View style={s.line} />
          </>
        )}
        <Row s={s} label="Notifications" value={access.notifications ? 'On' : 'Allow'} onPress={access.notifications ? undefined : allowNotifications} />
      </View>

      <Text style={s.heading}>Profile</Text>
      <View style={s.group}>
        <Row s={s} label={config.handle} detail={shown(page)} value="Open" onPress={() => Linking.openURL(page)} />
        <View style={s.line} />
        <Toggle {...toggles} label="Public history" value={config.public_history} onChange={(public_history) => set({ public_history })} />
        <View style={s.line} />
        <Row s={s} label="Add a device" value={code || 'Get a code'} onPress={pair} />
        <View style={s.line} />
        <Row s={s} label="Disconnect this device" onPress={() => tracker.disconnect()} />
        <View style={s.line} />
        <Row s={s} label="Delete my name" onPress={askToForget} />
      </View>
      {codeProblem ? <Text style={s.error}>{codeProblem}</Text> : null}
      {code ? <Text style={s.hint}>On your other device, open ima and choose "I already use ima on another device". Enter your name, {config.handle}, and the code. It works once, for 10 minutes.</Text> : null}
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
    body: { fontSize: 16, lineHeight: 23, color: c.text, marginTop: 8 },
    hint: { fontSize: 13, color: c.muted, marginTop: 8 },
    apart: { marginTop: 12 },
    below: { marginTop: 20, alignSelf: 'flex-start' },
    error: { fontSize: 14, color: c.title, marginTop: 12 },
    button: { marginTop: 20, minHeight: 48, borderRadius: 10, backgroundColor: c.accent, alignItems: 'center', justifyContent: 'center' },
    buttonText: { fontSize: 16, fontWeight: '600', color: c.bg },
    off: { opacity: 0.45 },
  });
