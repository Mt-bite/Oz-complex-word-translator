const { contextBridge, ipcRenderer } = require('electron');

contextBridge.exposeInMainWorld('mobHost', {
  getSettings: () => ipcRenderer.invoke('settings:get'),
  setSettings: (patch) => ipcRenderer.send('settings:set', patch),
  onSettings: (fn) => ipcRenderer.on('settings', (_e, s) => fn(s)),
  onCommand: (fn) => ipcRenderer.on('command', (_e, c) => fn(c)),
  onDictionary: (fn) => ipcRenderer.on('dictionary', (_e, payload) => fn(payload)),
  setPointerOver: (over) => ipcRenderer.send('pointer:over', over),
  reportState: (name) => ipcRenderer.send('state', name),
});
