const { mkdirSync, copyFileSync, rmSync, writeFileSync } = require('node:fs');
const { join } = require('node:path');
const { withAndroidManifest, withAndroidStyles, withAndroidColors, withDangerousMod, withMainApplication } = require('expo/config-plugins');

/** The system's questions look as Nuzky's own dialog (`ActionSheetHost`): `panel`, 20 dp corners and `accent` buttons. */
const DIALOG_BUTTON = 'DialogButton';
const DIALOG = {
  colorAccent: '#2997ff',
  colorBackgroundFloating: '#18181b',
  dialogCornerRadius: '20dp',
  buttonBarButtonStyle: `@style/${DIALOG_BUTTON}`,
};

const NIGHT = 'AppCompatDelegate.setDefaultNightMode(AppCompatDelegate.MODE_NIGHT_YES)';

/** What changes when a phone opens or closes: unless the app takes these itself, Android makes its screen again. */
const KEPT = ['density', 'screenLayout', 'screenSize', 'smallestScreenSize', 'orientation'];

/** What Nuzky uses but works without, as its permissions would otherwise keep it from phones and tablets that lack them. */
const OPTIONAL = ['android.hardware.camera', 'android.hardware.camera.autofocus', 'android.hardware.microphone'];

/**
 * What Expo's Android template leaves for the app to say: Nuzky is dark whatever the phone's theme is, opens on its own
 * background with the scissors instead of the template's placeholder, and keeps its left-to-right layout, as it is in
 * English only and the timeline runs from left to right. A phone that opens, closes or changes the size of its display
 * keeps the screen it shows.
 */
module.exports = function android(config) {
  const background = config.backgroundColor;

  config = withAndroidManifest(config, (mod) => {
    const { manifest } = mod.modResults;
    manifest.application[0].$['android:supportsRtl'] = 'false';
    const main = manifest.application[0].activity.find(({ $ }) => $['android:name'] === '.MainActivity');
    main.$['android:configChanges'] = [...new Set([...main.$['android:configChanges'].split('|'), ...KEPT])].join('|');
    const optional = OPTIONAL.map((name) => ({ $: { 'android:name': name, 'android:required': 'false' } }));
    manifest['uses-feature'] = [...(manifest['uses-feature'] ?? []).filter(({ $ }) => !OPTIONAL.includes($['android:name'])), ...optional];
    return mod;
  });

  config = withAndroidColors(config, (mod) => {
    const colors = mod.modResults.resources.color ?? [];
    mod.modResults.resources.color = [
      ...colors.filter((c) => c.$.name !== 'splashscreen_background'),
      { $: { name: 'splashscreen_background' }, _: background },
    ];
    return mod;
  });

  config = withAndroidStyles(config, (mod) => {
    const { resources } = mod.modResults;
    const app = resources.style.find((style) => style.$.name === 'AppTheme');
    app.$.parent = 'Theme.AppCompat.NoActionBar';
    const items = (values) => Object.entries(values).map(([name, _]) => ({ $: { name }, _ }));
    app.item = [...(app.item ?? []).filter(({ $ }) => !($.name in DIALOG)), ...items(DIALOG)];
    resources.style = [
      ...resources.style.filter((style) => style.$.name !== DIALOG_BUTTON),
      {
        $: { name: DIALOG_BUTTON, parent: 'Widget.AppCompat.Button.ButtonBar.AlertDialog' },
        item: items({ 'android:textAllCaps': 'false', textAllCaps: 'false' }),
      },
    ];
    return mod;
  });

  // The theme colours only Nuzky's own views: what Android draws for it, as the bar with Back and the menu of a misspelt
  // word, asks whether the app is in dark mode.
  config = withMainApplication(config, (mod) => {
    const { contents } = mod.modResults;
    if (contents.includes(NIGHT)) return mod;
    mod.modResults.contents = contents
      .replace('import android.content.res.Configuration\n', '$&import androidx.appcompat.app.AppCompatDelegate\n')
      .replace('    super.onCreate()\n', `$&    ${NIGHT}\n`);
    if (!mod.modResults.contents.includes(NIGHT)) throw new Error("Expo's MainApplication changed: plugins/android.js finds no onCreate");
    return mod;
  });

  return withDangerousMod(config, [
    'android',
    (mod) => {
      const { projectRoot, platformProjectRoot } = mod.modRequest;
      const res = join(platformProjectRoot, 'app/src/main/res');
      const write = (folder, name, text) => {
        mkdirSync(join(res, folder), { recursive: true });
        writeFileSync(join(res, folder, name), `<?xml version="1.0" encoding="utf-8"?>\n${text}\n`);
      };
      // The launcher icon's scissors stay inside the middle two thirds of the picture, which Android 12's own splash
      // screen shows of it.
      mkdirSync(join(res, 'drawable-xxxhdpi'), { recursive: true });
      copyFileSync(join(projectRoot, 'assets/adaptive-icon.png'), join(res, 'drawable-xxxhdpi/splash_scissors.png'));
      for (const density of ['mdpi', 'hdpi', 'xhdpi', 'xxhdpi', 'xxxhdpi'])
        rmSync(join(res, `drawable-${density}`, 'splashscreen_logo.png'), { force: true });
      write(
        'drawable',
        'splashscreen_logo.xml',
        `<layer-list xmlns:android="http://schemas.android.com/apk/res/android">
  <item android:drawable="@color/splashscreen_background" />
  <item android:gravity="center" android:width="288dp" android:height="288dp" android:drawable="@drawable/splash_scissors" />
</layer-list>`,
      );
      write(
        'values-v31',
        'splash.xml',
        `<resources>
  <style name="Theme.App.SplashScreen" parent="AppTheme">
    <item name="android:windowBackground">@color/splashscreen_background</item>
    <item name="android:windowSplashScreenBackground">@color/splashscreen_background</item>
    <item name="android:windowSplashScreenAnimatedIcon">@drawable/splash_scissors</item>
  </style>
</resources>`,
      );
      return mod;
    },
  ]);
};
