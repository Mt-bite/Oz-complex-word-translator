# Oz Complex Word Translator

A lightweight native Windows desktop companion (Oz the Raven, plus Bee and Axolotl) written in Rust that automatically looks up and explains complex English words whenever you highlight text.

## Download (Windows)

No runtime or setup required:

1. Go to the [**Latest Release**](https://github.com/Mt-bite/Oz-complex-word-translator/releases/latest).
2. Download **`Oz-Complex-Word-Translator.exe`**.
3. Double-click the downloaded `.exe` to launch Oz.
   - *Note:* Because the app is not code-signed with a paid certificate yet, Windows SmartScreen may show *"Windows protected your PC"*. Click **More info** -> **Run anyway**.

## How to Use

- **Look up words:** Highlight any English word in your browser, Google Docs, or desktop apps, and Oz flies over and displays the dictionary definition.
- **Interact:** Pet or grab & drag Oz with a mouse or touchscreen. Right-click (or long-press on touch) to switch mobs.
- **Settings:** Click the tray icon near the Windows clock to switch mobs, text box style (`Oz Scroll` / `Speech Bubble`), size, `Open at login`, or quit.

## Build From Source (Developers)

Requires a stable Rust toolchain on Windows:

```powershell
cargo test --manifest-path rust/Cargo.toml
cargo build --release --manifest-path rust/Cargo.toml
```

The release executable is written to `rust/target/release/oz-complex-word-translator.exe`.

Official release builds run on GitHub Actions with `OZ_REQUIRE_RESOURCES=1` and MSVC so the icon and Windows version metadata are always embedded.

## License

MIT
