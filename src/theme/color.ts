// Colour maths in OKLCH, where equal steps in lightness look equal in every hue.
export interface Lch { l: number; c: number; h: number }
type Rgb = [number, number, number];

export const isHex = (s: unknown): s is string => typeof s === "string" && /^#[0-9a-f]{6}$/i.test(s);
const rgb = (hex: string): Rgb => [1, 3, 5].map((i) => parseInt(hex.slice(i, i + 2), 16) / 255) as Rgb;
const toLinear = (v: number) => (v <= 0.04045 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4);
const toGamma = (v: number) => (v <= 0.0031308 ? v * 12.92 : 1.055 * v ** (1 / 2.4) - 0.055);
type Lab = [number, number, number];
function toLab(hex: string): Lab {
  const [r, g, b] = rgb(hex).map(toLinear);
  const l = Math.cbrt(0.4122214708 * r + 0.5363325363 * g + 0.0514459929 * b), m = Math.cbrt(0.2119034982 * r + 0.6806995451 * g + 0.1073969566 * b), s = Math.cbrt(0.0883024619 * r + 0.2817188376 * g + 0.6299787005 * b);
  return [0.2104542553 * l + 0.793617785 * m - 0.0040720468 * s, 1.9779984951 * l - 2.428592205 * m + 0.4505937099 * s, 0.0259040371 * l + 0.7827717662 * m - 0.808675766 * s];
}
function linear([L, a, b]: Lab): Rgb {
  const l = (L + 0.3963377774 * a + 0.2158037573 * b) ** 3, m = (L - 0.1055613458 * a - 0.0638541728 * b) ** 3, s = (L - 0.0894841775 * a - 1.291485548 * b) ** 3;
  return [4.0767416621 * l - 3.3077115913 * m + 0.2309699292 * s, -1.2684380046 * l + 2.6097574011 * m - 0.3413193965 * s, -0.0041960863 * l - 0.7034186147 * m + 1.707614701 * s];
}
const hex = (v: Rgb) => `#${v.map((x) => Math.round(Math.min(1, Math.max(0, toGamma(Math.max(0, x)))) * 255).toString(16).padStart(2, "0")).join("")}`;

export function toLch(color: string): Lch {
  const [l, a, b] = toLab(color);
  return { l, c: Math.hypot(a, b), h: ((Math.atan2(b, a) * 180) / Math.PI + 360) % 360 };
}
/** Colours a screen cannot show lose vividness, never hue or lightness. */
export function fromLch({ l, c, h }: Lch): string {
  const rad = (h * Math.PI) / 180, at = (k: number) => linear([l, k * Math.cos(rad), k * Math.sin(rad)]);
  const fits = (k: number) => at(k).every((v) => v >= -0.0005 && v <= 1.0005);
  if (fits(c)) return hex(at(c));
  let lo = 0, hi = c;
  for (let i = 0; i < 14; i++) { const mid = (lo + hi) / 2; if (fits(mid)) lo = mid; else hi = mid; }
  return hex(at(lo));
}
export function mix(a: string, b: string, t: number): string {
  const x = toLab(a), y = toLab(b);
  return hex(linear(x.map((v, i) => v + (y[i] - v) * t) as Lab));
}
const luminance = (color: string) => { const [r, g, b] = rgb(color).map(toLinear); return 0.2126 * r + 0.7152 * g + 0.0722 * b; };
export function contrast(a: string, b: string) { const x = luminance(a), y = luminance(b); return (Math.max(x, y) + 0.05) / (Math.min(x, y) + 0.05); }
export const worst = (color: string, on: string[]) => Math.min(...on.map((b) => contrast(color, b)));
/** The nearest shade of `color` that reads on every background, or black or white when none does. */
export function readable(color: string, on: string[], ratio: number): string {
  if (worst(color, on) >= ratio) return color;
  const from = toLch(color), up = worst("#ffffff", on) >= worst("#000000", on);
  for (let i = 1; i <= 50; i++) {
    const l = up ? from.l + ((1 - from.l) * i) / 50 : from.l * (1 - i / 50), next = fromLch({ ...from, l });
    if (worst(next, on) >= ratio) return next;
  }
  return up ? "#ffffff" : "#000000";
}
/** What `top` looks like over `under` when `alpha` of it is there, blended the way the screen does it. */
export const over = (top: string, under: string, alpha: number) => { const x = rgb(top), y = rgb(under); return `#${x.map((v, i) => Math.round((v * alpha + y[i] * (1 - alpha)) * 255).toString(16).padStart(2, "0")).join("")}`; };
export const faded = (color: string, alpha: number) => color + Math.round(alpha * 255).toString(16).padStart(2, "0");
