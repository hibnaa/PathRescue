/** Path helpers for display only; every decision about paths is made by the core. */

const split = (p: string) => {
  const unc = p.startsWith("\\\\");
  const parts = (unc ? p.slice(2) : p).split(/[\\/]/).filter(Boolean);
  if (unc && parts.length) parts[0] = "\\\\" + parts[0];
  return parts;
};

const same = (a: string, b: string) => a.toUpperCase() === b.toUpperCase();

export interface Aligned { head: string[]; old: string[]; new: string[]; tail: string[] }

/** Splits two paths into the parts they share and the part that changed. */
export function align(a: string, b: string): Aligned {
  const x = split(a), y = split(b);
  let h = 0;
  while (h < x.length && h < y.length && same(x[h], y[h])) h++;
  let t = 0;
  while (t < x.length - h && t < y.length - h && same(x[x.length - 1 - t], y[y.length - 1 - t])) t++;
  return { head: x.slice(0, h), old: x.slice(h, x.length - t), new: y.slice(h, y.length - t), tail: x.slice(x.length - t) };
}

export const segments = split;
export const baseName = (p: string) => split(p).at(-1) ?? p;
export const parentName = (p: string) => p.slice(0, Math.max(0, p.length - baseName(p).length)).replace(/[\\/]$/, "");
export const samePath = same;
