/** The playable part of a keyboard, in key widths, with the real row stagger. */
export interface KeyPos {
  code: string;
  label: string;
  row: number;
  x: number;
  /** Centre, used by the light effects. */
  cx: number;
  cy: number;
}

const ROWS: { offset: number; keys: [string, string][] }[] = [
  {
    offset: 0,
    keys: [...'1234567890'].map((d): [string, string] => [`Digit${d}`, d])
      .concat([['Minus', '-'], ['Equal', '=']]),
  },
  {
    offset: 0.5,
    keys: [...'QWERTYUIOP'].map((l): [string, string] => [`Key${l}`, l])
      .concat([['BracketLeft', '['], ['BracketRight', ']']]),
  },
  {
    offset: 0.75,
    keys: [...'ASDFGHJKL'].map((l): [string, string] => [`Key${l}`, l])
      .concat([['Semicolon', ';'], ['Quote', "'"]]),
  },
  {
    offset: 1.25,
    keys: [...'ZXCVBNM'].map((l): [string, string] => [`Key${l}`, l])
      .concat([['Comma', ','], ['Period', '.'], ['Slash', '/']]),
  },
];

export const KEYS: KeyPos[] = ROWS.flatMap(({ offset, keys }, row) =>
  keys.map(([code, label], i) => ({
    code, label, row, x: offset + i, cx: offset + i + 0.5, cy: row + 0.5,
  })),
);

export const BOARD_W = 12.5;
export const BOARD_H = 4;
/** Every project has the eight that keys 1 to 8 reach. Playing keys can lead to more. */
export const CHAINS = 8;
export const MAX_CHAINS = 32;

export const KEY_INDEX = new Map(KEYS.map((k, i) => [k.code, i]));
export const isKey = (code: string) => KEY_INDEX.has(code);

/** 0 to 7 for Digit1 to Digit8, or -1. */
export function chainOf(code: string): number {
  const m = /^Digit([1-8])$/.exec(code);
  return m ? Number(m[1]) - 1 : -1;
}

/** Keys in the order auto-fill uses them: letters first, then the number row. */
export function fillOrder(numberRow: 'chains' | 'pads'): string[] {
  const letters = KEYS.filter((k) => k.row > 0);
  const numbers = KEYS.filter((k) => k.row === 0 && (numberRow === 'pads' || chainOf(k.code) < 0));
  return [...letters, ...numbers].map((k) => k.code);
}
