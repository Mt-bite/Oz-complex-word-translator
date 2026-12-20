const { contextBridge, ipcRenderer } = require('electron');

contextBridge.exposeInMainWorld('mobHost', {
  getSettings: () => ipcRenderer.invoke('settings:get'),
  setSettings: (patch) => ipcRenderer.send('settings:set', patch),
  onSettings: (fn) => ipcRenderer.on('settings', (_e, s) => fn(s)),
  onCommand: (fn) => ipcRenderer.on('command', (_e, c) => fn(c)),
  onDictionary: (fn) => ipcRenderer.on('dictionary', (_e, payload) => fn(payload)),
  onCursorMove: (fn) => ipcRenderer.on('cursor:move', (_e, pos) => fn(pos)),
  setPointerOver: (over) => ipcRenderer.send('pointer:over', over),
  setInteractiveRects: (rects) => ipcRenderer.send('interactive:rects', rects),
  reportState: (name) => ipcRenderer.send('state', name),
});
