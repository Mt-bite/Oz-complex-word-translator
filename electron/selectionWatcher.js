import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { spawn } from 'node:child_process';
import { normalizeWord } from './dictionary.js';

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const HELPER_PATH = path
  .join(__dirname, 'selection-helper.ps1')
  .replace(`${path.sep}app.asar${path.sep}`, `${path.sep}app.asar.unpacked${path.sep}`);
const DEDUPE_MS = 1200;

/**
 * Watches Windows text selection passively via a PowerShell UI Automation helper.
 * Emits normalized 1-2 word selections with physical screen coordinates.
 */
export function createSelectionWatcher({ ignorePid = process.pid, cacheDir = '', onSelection } = {}) {
  let child = null;
  let buffer = '';
  let lastWord = '';
  let lastAt = 0;

  function handleLine(line) {
    const trimmed = line.trim();
    if (!trimmed) return;
    let data;
    try {
      data = JSON.parse(trimmed);
    } catch {
      return;
    }
    const word = normalizeWord(data?.text);
    if (!word) return;

    const now = Date.now();
    if (word === lastWord && now - lastAt < DEDUPE_MS) return;
    lastWord = word;
    lastAt = now;

    const y = Number.isFinite(data.y) ? data.y : 0;
    onSelection?.({
      word,
      x: Number.isFinite(data.x) ? data.x : 0,
      y,
      bottom: Number.isFinite(data.bottom) ? data.bottom : y,
    });
  }

  function start() {
    if (process.platform !== 'win32' || child) return;
    buffer = '';
    const args = ['-NoProfile', '-ExecutionPolicy', 'Bypass', '-STA', '-File', HELPER_PATH, '-IgnorePid', String(ignorePid)];
    if (cacheDir) args.push('-CacheDir', cacheDir);
    child = spawn('powershell.exe', args, { stdio: ['ignore', 'pipe', 'pipe'], windowsHide: true });

    child.stdout.setEncoding('utf8');
    child.stdout.on('data', (chunk) => {
      buffer += chunk;
      let idx;
      while ((idx = buffer.indexOf('\n')) !== -1) {
        const line = buffer.slice(0, idx);
        buffer = buffer.slice(idx + 1);
        handleLine(line);
      }
    });

    child.stderr.setEncoding('utf8');
    child.stderr.on('data', (err) => {
      const msg = err.trim();
      if (msg) console.warn('[selection-watcher]', msg);
    });

    child.on('exit', () => {
      child = null;
    });
  }

  function stop() {
    if (!child) return;
    const proc = child;
    child = null;
    try {
      proc.kill();
    } catch {}
  }

  return { start, stop };
}
