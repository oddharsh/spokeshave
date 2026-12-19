// Brotli's answer for a single output moves by about 100 B over the corpus when
// local names are only permuted, more than most passes save. So a size compared
// across builds or engines is the mean over seeded permutations of each file's
// one-letter names, and permutation k is the same for every caller.
import { brotliCompressSync, constants } from "node:zlib";

export const PERMUTATIONS = 64;

export const brotli = (text: string) =>
  brotliCompressSync(text, {
    params: {
      [constants.BROTLI_PARAM_QUALITY]: 11,
      [constants.BROTLI_PARAM_SIZE_HINT]: Buffer.byteLength(text),
    },
  }).length;

function seeded(seed: number): () => number {
  return () => {
    seed = (seed + 0x6d2b79f5) | 0;
    let t = Math.imul(seed ^ (seed >>> 15), 1 | seed);
    t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
}

// A one-letter word that isn't a property, a string or inside a template. A
// regex is enough here: it applies to both sides alike, and a letter it takes
// from a string moves both by the same amount.
const NAME = /(?<![\w$.\\"'`-])[A-Za-z](?![\w$\\"'`-])/g;

/** Brotli sizes of `code` under each permutation; permutation 0 is `code` itself. */
export function permutedSizes(code: string): number[] {
  const letters = [...new Set(code.match(NAME))].sort();
  return Array.from({ length: PERMUTATIONS }, (_, k) => {
    const random = seeded(k * 7919);
    const to = [...letters];
    for (let i = k === 0 ? 0 : to.length - 1; i > 0; i--) {
      const j = Math.floor(random() * (i + 1));
      [to[i], to[j]] = [to[j]!, to[i]!];
    }
    const map = new Map(letters.map((letter, i) => [letter, to[i]!]));
    return brotli(code.replace(NAME, (letter) => map.get(letter)!));
  });
}

// renameForBrotli is a greedy search, and where it ends depends on the names it
// starts from. On 2026-12-18 its result over 16 starting namings had a standard
// deviation of 28.0 B on tuned, 13.5 on study and 18.0 on held out, while the
// permutations alone put about 5 B on a difference. Each start is the same
// program with its names shuffled (shuffleNames), and start 0 is the
// minifier's own naming.
export const STARTS = 16;

/** A file's mean size over the permutations. */
export const meanSize = (code: string) =>
  permutedSizes(code).reduce((sum, size) => sum + size, 0) / PERMUTATIONS;

/**
 * Mean and standard error of `a - b`, each one total per start. A start's
 * seed shuffles two programs differently, so the samples are independent.
 */
export function startsDifference(a: number[], b: number[]) {
  const mean = (xs: number[]) => xs.reduce((s, x) => s + x, 0) / xs.length;
  const variance = (xs: number[]) =>
    xs.length < 2
      ? 0
      : xs.reduce((s, x) => s + (x - mean(xs)) ** 2, 0) / (xs.length - 1);
  return {
    mean: mean(a) - mean(b),
    error: Math.sqrt(variance(a) / a.length + variance(b) / b.length),
  };
}
