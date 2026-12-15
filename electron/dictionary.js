const API_BASE = 'https://api.dictionaryapi.dev/api/v2/entries/en';
const CACHE_LIMIT = 500;
const MAX_SENSES_PER_POS = 3;
const cache = new Map();

/**
 * Normalizes a raw text selection into a clean 1-2 word English lookup candidate,
 * returning null for empty strings, newlines, URLs, long phrases, or non-word tokens.
 */
export function normalizeWord(raw) {
  if (typeof raw !== 'string') return null;
  const cleaned = raw.replace(/[\u200B-\u200D\uFEFF\uFFFC]/g, '').trim();
  if (!cleaned || /[\r\n]/.test(cleaned)) return null;

  let text = cleaned.replace(/^[\s.,;:!?"'()[\]{}<>—–\-‘’“”]+|[\s.,;:!?"'()[\]{}<>—–\-‘’“”]+$/g, '');
  text = text.replace(/\s+/g, ' ');
  if (!text || text.length > 40) return null;
  if (/https?:\/\/|www\.|[\\/@#$%^&*=+`~|]/i.test(text)) return null;

  const words = text.split(' ');
  if (words.length > 2) return null;
  if (!/^[A-Za-z][A-Za-z'\-\s]{0,39}$/.test(text)) return null;

  return text.toLowerCase();
}

function buildStemFallbacks(word) {
  if (word.includes(' ') || word.length < 4) return [];
  const candidates = [];
  if (word.endsWith('ies') && word.length > 4) candidates.push(`${word.slice(0, -3)}y`);
  if (word.endsWith('es') && word.length > 4) candidates.push(word.slice(0, -2));
  if (word.endsWith('s') && !word.endsWith('ss')) candidates.push(word.slice(0, -1));
  if (word.endsWith('ied') && word.length > 4) candidates.push(`${word.slice(0, -3)}y`);
  if (word.endsWith('ed') && word.length > 4) {
    candidates.push(word.slice(0, -2));
    candidates.push(word.slice(0, -1));
  }
  if (word.endsWith('ing') && word.length > 5) {
    candidates.push(word.slice(0, -3));
    candidates.push(`${word.slice(0, -3)}e`);
  }
  return [...new Set(candidates)].filter((c) => c.length >= 2);
}

function parseEntry(payload, fallbackWord) {
  const first = Array.isArray(payload) ? payload[0] : null;
  if (!first || !Array.isArray(first.meanings)) return null;

  const meanings = [];
  let totalDefinitions = 0;

  for (const m of first.meanings) {
    const partOfSpeech = typeof m.partOfSpeech === 'string' ? m.partOfSpeech : '';
    const defs = Array.isArray(m.definitions)
      ? m.definitions
          .filter((d) => typeof d?.definition === 'string' && d.definition.trim())
          .slice(0, MAX_SENSES_PER_POS)
          .map((d) => ({
            definition: d.definition.trim(),
            ...(typeof d.example === 'string' && d.example.trim() ? { example: d.example.trim() } : {}),
          }))
      : [];

    if (defs.length > 0) {
      meanings.push({ partOfSpeech, definitions: defs });
      totalDefinitions += defs.length;
    }
  }

  if (totalDefinitions === 0) return null;

  const primary = {
    partOfSpeech: meanings[0].partOfSpeech,
    definition: meanings[0].definitions[0].definition,
    ...(meanings[0].definitions[0].example ? { example: meanings[0].definitions[0].example } : {}),
  };

  return {
    ok: true,
    word: typeof first.word === 'string' ? first.word : fallbackWord,
    primary,
    meanings,
    totalDefinitions,
  };
}

async function fetchWord(word) {
  const res = await fetch(`${API_BASE}/${encodeURIComponent(word)}`, {
    signal: AbortSignal.timeout(5000),
  });
  if (res.status === 404) return { status: 404 };
  if (!res.ok) throw new Error(`Dictionary HTTP ${res.status}`);
  const data = await res.json();
  return { status: 200, data };
}

function setCache(key, value) {
  if (cache.size >= CACHE_LIMIT) {
    const oldest = cache.keys().next().value;
    cache.delete(oldest);
  }
  cache.set(key, value);
}

/**
 * Looks up a word from dictionaryapi.dev with in-memory caching and stem fallbacks.
 * Strips all pronunciation/phonetic/audio fields.
 */
export async function lookupWord(raw) {
  const word = normalizeWord(raw);
  if (!word) return { ok: false, word: String(raw ?? '').trim(), reason: 'invalid' };

  if (cache.has(word)) return cache.get(word);

  try {
    let resp = await fetchWord(word);
    if (resp.status === 404) {
      for (const stem of buildStemFallbacks(word)) {
        const stemResp = await fetchWord(stem);
        if (stemResp.status === 200) {
          resp = stemResp;
          break;
        }
      }
    }

    if (resp.status === 404) {
      const notFound = { ok: false, word, reason: 'not_found' };
      setCache(word, notFound);
      return notFound;
    }

    const parsed = parseEntry(resp.data, word);
    if (!parsed) {
      const notFound = { ok: false, word, reason: 'not_found' };
      setCache(word, notFound);
      return notFound;
    }

    setCache(word, parsed);
    return parsed;
  } catch {
    return { ok: false, word, reason: 'offline' };
  }
}
