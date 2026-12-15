import fs from 'node:fs';
import path from 'node:path';
import { app } from 'electron';

export const SIZES = { small: 75, medium: 105, large: 145 };
export const MOBS = { bee: 'Bee', axolotl: 'Axolotl', raven: 'Raven' };
export const TEXT_BOX_STYLES = {
  auto: 'Auto (Side box for Raven)',
  scroll: 'Oz Scroll',
  bubble: 'Speech Bubble',
};

const LEGACY_SIZES = { 150: SIZES.small, 210: SIZES.medium, 290: SIZES.large, 44: SIZES.small, 60: SIZES.medium, 84: SIZES.large };

export const DEFAULTS = {
  mob: 'bee',
  petSize: SIZES.medium,
  autoWalk: true,
  walkSpeed: 1,
  idleSleepMin: 5,
  openAtLogin: false,
  autoExplain: true,
  textBoxStyle: 'auto',
};

const file = () => path.join(app.getPath('userData'), 'settings.json');

export function loadSettings() {
  let stored = {};
  try {
    stored = JSON.parse(fs.readFileSync(file(), 'utf8'));
  } catch {
    stored = {};
  }
  const settings = { ...DEFAULTS };
  for (const key of Object.keys(DEFAULTS)) if (key in stored) settings[key] = stored[key];
  if (settings.petSize in LEGACY_SIZES) settings.petSize = LEGACY_SIZES[settings.petSize];
  else if (!Object.values(SIZES).includes(settings.petSize)) settings.petSize = DEFAULTS.petSize;
  if (!(settings.textBoxStyle in TEXT_BOX_STYLES)) settings.textBoxStyle = DEFAULTS.textBoxStyle;
  return settings;
}

export function saveSettings(settings) {
  fs.mkdirSync(path.dirname(file()), { recursive: true });
  fs.writeFileSync(file(), JSON.stringify(settings, null, 2));
}
