/** The light colours. Projects store indexes into this list. */
export const PALETTE = [
  { name: 'Red', hex: '#ff2b48' },
  { name: 'Orange', hex: '#ff7a1c' },
  { name: 'Amber', hex: '#ffb414' },
  { name: 'Yellow', hex: '#ffe636' },
  { name: 'Lime', hex: '#9df23a' },
  { name: 'Green', hex: '#1cdc6a' },
  { name: 'Mint', hex: '#27f0bd' },
  { name: 'Cyan', hex: '#1fcbff' },
  { name: 'Blue', hex: '#2f6dff' },
  { name: 'Violet', hex: '#7d42ff' },
  { name: 'Magenta', hex: '#dc35ff' },
  { name: 'Pink', hex: '#ff4fa4' },
  { name: 'White', hex: '#ffffff' },
];

export const RGB = PALETTE.map(({ hex }) => [
  parseInt(hex.slice(1, 3), 16) / 255,
  parseInt(hex.slice(3, 5), 16) / 255,
  parseInt(hex.slice(5, 7), 16) / 255,
] as const);

export const hex = (i: number) => PALETTE[i]?.hex ?? PALETTE[12].hex;

/** Clip colours run from deep sounds to bright ones. */
export const CLIP_RAMP = [0, 1, 2, 4, 6, 7, 8, 9, 11];

export const KEYSETS = [
  { id: 'harbour', name: 'Harbour', caps: ['#c6d4ea', '#ffb31f', '#1c2148'] },
  { id: 'sorbet', name: 'Sorbet', caps: ['#f5cbd3', '#e2336f', '#43163a'] },
  { id: 'matcha', name: 'Matcha', caps: ['#c9dcb6', '#f2714e', '#1b3626'] },
  { id: 'slate', name: 'Slate', caps: ['#d3d6da', '#2f62ff', '#1f232b'] },
];
