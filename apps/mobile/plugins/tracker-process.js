// The tracker service runs in its own process (":tracker" in the module's
// manifest) so that the part that is always on is a few megabytes, not the
// whole React Native app. Android still creates the Application object in
// that process; this makes it stop there before React Native is loaded.

const { withMainApplication } = require('expo/config-plugins');

const GUARD = 'if (dev.lh3k.ima.tracker.TrackerService.inTrackerProcess()) return';

function guard(source, call) {
  if (!source.includes(call)) throw new Error(`tracker-process: "${call}" was not found in MainApplication`);
  return source.replace(call, `${call}\n    ${GUARD}`);
}

module.exports = function withTrackerProcess(config) {
  return withMainApplication(config, (mod) => {
    if (!mod.modResults.contents.includes(GUARD)) {
      let source = mod.modResults.contents;
      source = guard(source, 'super.onCreate()');
      source = guard(source, 'super.onConfigurationChanged(newConfig)');
      mod.modResults.contents = source;
    }
    return mod;
  });
};
