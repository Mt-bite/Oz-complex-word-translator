import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { app, BrowserWindow, Menu, Tray, ipcMain, nativeImage, powerMonitor, screen } from 'electron';
import { MOBS, SIZES, TEXT_BOX_STYLES, loadSettings, saveSettings } from './settings.js';
import { lookupWord } from './dictionary.js';
import { createSelectionWatcher } from './selectionWatcher.js';

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const DEV_URL = process.env.VITE_DEV_SERVER_URL;
const IDLE_POLL_MS = 15_000;
const CURSOR_POLL_MS = 40;
const ASLEEP = new Set(['sleep', 'sleepy']);

const settings = loadSettings();
let win = null;
let tray = null;
let beeState = 'boot';
let idleSleeping = false;
let lookupSeq = 0;
let watcher = null;
let pointerOver = false;
let lastPointerOverAt = 0;
let hasCustomShape = false;
let currentShapeRects = null;
let currentShapeKey = '';
let lastCursor = null;

if (!app.requestSingleInstanceLock()) {
  console.log('Minecraft Mob is already running (check the menu bar). Quitting this copy.');
  app.quit();
}

// Keep the transparent click-through overlay at the full primary workArea so landing never resizes the canvas.
function workAreaBounds() {
  return screen.getPrimaryDisplay().workArea;
}

const IS_MAC = process.platform === 'darwin';

function applyBounds() {
  if (!win) return;
  const bounds = workAreaBounds();
  if (!IS_MAC) win.setResizable(true);
  win.setBounds(bounds);
  if (!IS_MAC) win.setResizable(false);
  if (hasCustomShape && currentShapeRects && typeof win.setShape === 'function') {
    win.setShape(currentShapeRects);
  }
}

function createWindow() {
  win = new BrowserWindow({
    ...workAreaBounds(),
    transparent: true,
    frame: false,
    hasShadow: false,
    resizable: false,
    movable: false,
    minimizable: false,
    maximizable: false,
    fullscreenable: false,
    focusable: false,
    skipTaskbar: true,
    alwaysOnTop: true,
    acceptFirstMouse: true,
    hiddenInMissionControl: true,
    show: false,
    webPreferences: {
      preload: path.join(__dirname, 'preload.cjs'),
      contextIsolation: true,
      sandbox: true,
      backgroundThrottling: false,
    },
  });
  win.setAlwaysOnTop(true, IS_MAC ? 'floating' : 'screen-saver');
  if (IS_MAC) win.setVisibleOnAllWorkspaces(true, { visibleOnFullScreen: true });
  win.setIgnoreMouseEvents(true, { forward: true });
  win.once('ready-to-show', () => win.showInactive());
  win.on('closed', () => {
    win = null;
    hasCustomShape = false;
    currentShapeRects = null;
    currentShapeKey = '';
  });

  if (DEV_URL) win.loadURL(DEV_URL);
  else win.loadFile(path.join(__dirname, '..', 'dist', 'index.html'));
}

const send = (channel, payload) => win?.webContents.send(channel, payload);
const command = (type, extra = {}) => send('command', { type, ...extra });

function applySettings(patch) {
  Object.assign(settings, patch);
  saveSettings(settings);
  if ('openAtLogin' in patch) app.setLoginItemSettings({ openAtLogin: settings.openAtLogin });
  if ('autoExplain' in patch) syncWatcher();
  send('settings', settings);
  buildTray();
}

function syncWatcher() {
  if (!watcher) return;
  if (settings.autoExplain) watcher.start();
  else watcher.stop();
}

async function handleSelection({ word, x, y, bottom }) {
  if (!win || !settings.autoExplain) return;
  if (pointerOver || Date.now() - lastPointerOverAt < 180) return;
  const { workArea } = screen.getPrimaryDisplay();
  const dip = screen.screenToDipPoint({ x, y });
  const dipBottom = screen.screenToDipPoint({ x, y: bottom ?? y });
  const anchor = {
    x: dip.x - workArea.x,
    y: dip.y - workArea.y,
    bottom: dipBottom.y - workArea.y,
  };

  const requestId = ++lookupSeq;
  send('dictionary', { phase: 'loading', requestId, word, anchor });

  const entry = await lookupWord(word);
  if (requestId === lookupSeq) {
    send('dictionary', { phase: 'result', requestId, word, entry, anchor });
  }
}

function buildTray() {
  if (!tray) {
    const iconName = IS_MAC ? 'trayTemplate.png' : 'trayWin.png';
    const icon = nativeImage.createFromPath(path.join(__dirname, '..', 'assets', iconName));
    if (IS_MAC) icon.setTemplateImage(true);
    tray = new Tray(icon);
    tray.setToolTip('Minecraft Mob');
    if (!IS_MAC) tray.on('click', () => tray.popUpContextMenu());
  }
  const asleep = ASLEEP.has(beeState);
  const radio = (label, key, value) => ({ label, type: 'radio', checked: settings[key] === value, click: () => applySettings({ [key]: value }) });

  tray.setContextMenu(Menu.buildFromTemplate([
    { label: asleep ? 'Wake up' : 'Go to sleep', click: () => command('trigger', { name: asleep ? 'wake' : 'sleepy' }) },
    { label: 'Dance', click: () => command('trigger', { name: 'dance' }), enabled: !asleep },
    { label: 'Wave', click: () => command('trigger', { name: 'wave' }), enabled: !asleep },
    { type: 'separator' },
    { label: 'Wanders around', type: 'checkbox', checked: settings.autoWalk, click: (i) => applySettings({ autoWalk: i.checked }) },
    { label: 'Auto-explain highlighted text', type: 'checkbox', checked: settings.autoExplain, click: (i) => applySettings({ autoExplain: i.checked }) },
    {
      label: 'Mob',
      submenu: Object.entries(MOBS).map(([key, label]) => radio(label, 'mob', key)),
    },
    {
      label: 'Text box',
      submenu: [
        {
          label: TEXT_BOX_STYLES.auto,
          type: 'checkbox',
          checked: settings.textBoxStyle === 'auto',
          click: () => applySettings({ textBoxStyle: 'auto' }),
        },
        {
          label: 'Side text box',
          submenu: [
            {
              label: TEXT_BOX_STYLES.scroll,
              type: 'checkbox',
              checked: settings.textBoxStyle === 'scroll',
              click: () => applySettings({ textBoxStyle: 'scroll' }),
            },
          ],
        },
        {
          label: TEXT_BOX_STYLES.bubble,
          type: 'checkbox',
          checked: settings.textBoxStyle === 'bubble',
          click: () => applySettings({ textBoxStyle: 'bubble' }),
        },
      ],
    },
    {
      label: 'Size',
      submenu: Object.entries(SIZES).map(([name, px]) => radio(name[0].toUpperCase() + name.slice(1), 'petSize', px)),
    },
    {
      label: 'Sleep when idle',
      submenu: [radio('Never', 'idleSleepMin', 0), radio('After 2 min', 'idleSleepMin', 2), radio('After 5 min', 'idleSleepMin', 5), radio('After 15 min', 'idleSleepMin', 15)],
    },
    { label: 'Open at login', type: 'checkbox', checked: settings.openAtLogin, click: (i) => applySettings({ openAtLogin: i.checked }) },
    { type: 'separator' },
    { label: 'Quit Minecraft Mob', role: 'quit' },
  ]));
}

function pollIdle() {
  const idle = powerMonitor.getSystemIdleTime();
  const limit = settings.idleSleepMin * 60;
  if (limit > 0 && !idleSleeping && idle >= limit) {
    idleSleeping = true;
    if (!ASLEEP.has(beeState)) command('trigger', { name: 'sleepy' });
  } else if (idleSleeping && idle < IDLE_POLL_MS / 1000) {
    idleSleeping = false;
    if (ASLEEP.has(beeState)) command('trigger', { name: 'wake', surprised: true });
  }
}

ipcMain.handle('settings:get', () => settings);
ipcMain.on('settings:set', (_e, patch) => applySettings(patch));
ipcMain.on('pointer:over', (_e, over) => {
  pointerOver = Boolean(over);
  lastPointerOverAt = Date.now();
  if (!hasCustomShape) win?.setIgnoreMouseEvents(!over, { forward: true });
});
ipcMain.on('interactive:rects', (_e, rawRects) => {
  if (IS_MAC || !win || typeof win.setShape !== 'function' || !Array.isArray(rawRects)) return;
  const { width: maxW, height: maxH } = win.getBounds();
  const rects = [];
  for (const r of rawRects) {
    if (!r) continue;
    const x1 = Math.max(0, Math.min(maxW, Math.round(r.x)));
    const y1 = Math.max(0, Math.min(maxH, Math.round(r.y)));
    const x2 = Math.max(0, Math.min(maxW, Math.round(r.x + r.width)));
    const y2 = Math.max(0, Math.min(maxH, Math.round(r.y + r.height)));
    if (x2 > x1 && y2 > y1) {
      rects.push({ x: x1, y: y1, width: x2 - x1, height: y2 - y1 });
    }
  }
  if (rects.length === 0) rects.push({ x: 0, y: 0, width: 1, height: 1 });
  const key = rects.map((r) => `${r.x},${r.y},${r.width},${r.height}`).join('|');
  if (hasCustomShape && key === currentShapeKey) return;
  currentShapeRects = rects;
  currentShapeKey = key;
  if (!hasCustomShape) {
    hasCustomShape = true;
    win.setIgnoreMouseEvents(false);
  }
  win.setShape(rects);
});
ipcMain.on('state', (_e, name) => {
  if (ASLEEP.has(name) !== ASLEEP.has(beeState)) {
    beeState = name;
    buildTray();
  } else beeState = name;
});

app.whenReady().then(() => {
  app.dock?.hide();
  createWindow();
  buildTray();
  watcher = createSelectionWatcher({ ignorePid: process.pid, cacheDir: app.getPath('userData'), onSelection: handleSelection });
  syncWatcher();
  setInterval(pollIdle, IDLE_POLL_MS);
  if (!IS_MAC) {
    setInterval(() => {
      if (!win || !hasCustomShape || pointerOver) return;
      const pt = screen.getCursorScreenPoint();
      if (lastCursor && pt.x === lastCursor.x && pt.y === lastCursor.y) return;
      lastCursor = pt;
      const wa = workAreaBounds();
      send('cursor:move', { x: pt.x - wa.x, y: pt.y - wa.y });
    }, CURSOR_POLL_MS);
  }
  screen.on('display-metrics-changed', () => applyBounds());
  screen.on('display-added', () => applyBounds());
  screen.on('display-removed', () => applyBounds());
});

app.on('before-quit', () => watcher?.stop());
app.on('window-all-closed', () => {
  watcher?.stop();
  app.quit();
});
app.on('second-instance', () => win?.showInactive());
