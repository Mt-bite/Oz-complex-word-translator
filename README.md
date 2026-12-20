# Oz Complex Word Translator

An interactive 3D desktop companion (Oz the Raven, plus Bee and Axolotl) that automatically looks up and explains complex English words whenever you highlight text.

## Download (Windows)

No Node.js or coding setup required:

1. Go to the [**Latest Release**](https://github.com/Mt-bite/Oz-complex-word-translator/releases/latest).
2. Download either:
   - **`Oz-Complex-Word-Translator-Setup-1.0.0.exe`** — standard Windows installer (adds a Start Menu and Desktop shortcut).
   - **`Oz-Complex-Word-Translator-Portable-1.0.0.exe`** — standalone `.exe` you can double-click and run immediately without installing.
3. Double-click the downloaded `.exe` to launch Oz.
   - *Note:* Because the app is not code-signed with a paid certificate yet, Windows SmartScreen may show *"Windows protected your PC"*. Click **More info** -> **Run anyway**.

## How to Use

- **Look up words:** Highlight any English word in your browser, Google Docs, or desktop apps — Oz flies over and displays the dictionary definition.
- **Interact:** Pet or grab & drag Oz with a mouse or touchscreen. Right-click (or long-press on touch) to switch mobs.
- **Settings:** Click the tray icon near the Windows clock to switch mobs, text box style (`Oz Scroll` / `Speech Bubble`), size, `Open at login`, or quit.

## Build From Source (Developers)

```bash
npm install
npm start
```

Package Windows installers locally into `release/`:

```bash
npm run dist:win
```

## License

MIT
