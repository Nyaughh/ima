// Signs release builds with the release key when the build is told where it
// is (scripts/release.mjs does that), and with the debug key otherwise.
//
// Android only installs an update over an app that was signed with the same
// key, so every published build has to use the one key. It is never in the
// repo: the build reads its path and its password file from the environment.

const { withAppBuildGradle } = require('expo/config-plugins');

const MARK = "System.getenv('IMA_KEYSTORE')";

const RELEASE = `
        release {
            def keystore = ${MARK}
            if (keystore) {
                def password = new File(System.getenv('IMA_KEYSTORE_PASSWORD_FILE')).text.trim()
                storeFile file(keystore)
                storePassword password
                keyAlias 'ima'
                keyPassword password
            }
        }`;

module.exports = function withReleaseSigning(config) {
  return withAppBuildGradle(config, (mod) => {
    let source = mod.modResults.contents;
    if (source.includes(MARK)) return mod;

    const configs = 'signingConfigs {';
    const debug = 'signingConfig signingConfigs.debug';
    const last = source.lastIndexOf(debug);
    if (!source.includes(configs) || last < 0 || last === source.indexOf(debug)) {
      throw new Error('release-signing: build.gradle is not laid out the way this plugin expects');
    }
    // The last one is the release build type's; the first is the debug one's.
    source = source.slice(0, last) + `signingConfig ${MARK} ? signingConfigs.release : signingConfigs.debug` + source.slice(last + debug.length);
    source = source.replace(configs, configs + RELEASE);
    mod.modResults.contents = source;
    return mod;
  });
};
