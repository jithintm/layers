import type { Look, Side } from "./theme";

const glow = (name: string, colors: string[], strength = 55, grain = 18, angle = 160, light: Side = {}, dark: Side = {}): Look => ({ id: name.toLowerCase().replace(/\W+/g, "-"), name, colors, angle, strength, grain, light, dark });
/** Order: window colours, work area, text, accent, green, sky, amber, violet, rose, teal. */
const set = (s: string): Side => { const [chrome, surface, text, accent, green, sky, amber, violet, rose, teal] = s.split(" "); const h = (c: string) => `#${c}`; return { chrome: chrome.split("/").map(h), surface: h(surface), text: h(text), accent: h(accent), green: h(green), sky: h(sky), amber: h(amber), violet: h(violet), rose: h(rose), teal: h(teal) }; };
const classic = (name: string, colors: string[], light: string, dark: string): Look => glow(name, colors, 40, 0, 180, set(light), set(dark));

/** How the app is designed. While it is picked the stylesheet's own colours are used; these are for its card and for copies of it. */
export const PLAIN: Look = {
  id: "layers", name: "Layers", colors: ["#7d8898"], angle: 180, strength: 20, grain: 0,
  light: { chrome: ["#f6f6f6"], surface: "#ffffff", text: "#171717", accent: "#0f62e6" },
  dark: { chrome: ["#1e1e1f"], surface: "#151516", text: "#ebebeb", accent: "#3b7ff0" },
};

/** The first one is the default. */
export const LOOKS: Look[] = [
  PLAIN,
  glow("Iris", ["#8b7bff", "#f2a3c7"], 45),
  glow("Aurora", ["#2dd4a7", "#38a9f8", "#8b7cf8"], 60),
  glow("Sunset", ["#ff8a4c", "#ff5c9a", "#8b5cf6"], 62),
  glow("Lagoon", ["#22c7e8", "#3b74f6"], 58),
  glow("Peach", ["#ffb27a", "#ff8fa8"], 48),
  glow("Orchid", ["#e26bf5", "#7c5cf6"], 58),
  glow("Moss", ["#a3c940", "#1fa971"], 48),
  glow("Ember", ["#f9862e", "#d92b4b"], 58, 24),
  glow("Midnight", ["#2b57d9", "#5b36c9"], 50, 14, 200),
  glow("Dune", ["#d9b27c", "#c98f7a"], 42, 26),
  glow("Blossom", ["#ff9ac4", "#b9a2ff", "#8fd3ff"], 52),
  glow("Graphite", ["#8a8f98"], 25, 0),
  classic("Catppuccin", ["#cba6f7", "#89b4fa"], "dce0e8/e6e9ef eff1f5 4c4f69 8839ef 40a02b 1e66f5 fe640b 8839ef d20f39 179299", "11111b/181825 1e1e2e cdd6f4 cba6f7 a6e3a1 89b4fa fab387 cba6f7 f38ba8 94e2d5"),
  classic("Tokyo Night", ["#7aa2f7", "#bb9af7"], "d0d5e3/d6daea e9eaf1 343b58 2e7de9 587539 2e7de9 b15c00 9854f1 f52a65 118c74", "16161e/1b1c2b 1a1b26 c0caf5 7aa2f7 9ece6a 7dcfff ff9e64 bb9af7 f7768e 73daca"),
  classic("Rosé Pine", ["#c4a7e7", "#ebbcba"], "f2e9e1/f4ede8 fffaf3 575279 907aa9 286983 56949f ea9d34 907aa9 b4637a 286983", "191724/211e30 1f1d2e e0def4 c4a7e7 9ccfd8 9ccfd8 f6c177 c4a7e7 eb6f92 31748f"),
  classic("Nord", ["#88c0d0", "#5e81ac"], "d8dee9/e5e9f0 f4f6fa 2e3440 5e81ac 5b7a3f 5e81ac b0633a 8a5f86 bf616a 3f7f7c", "292e39/2e3440 323846 e5e9f0 88c0d0 a3be8c 81a1c1 ebcb8b b48ead d2747d 8fbcbb"),
  classic("Dracula", ["#bd93f9", "#ff79c6"], "ece9df/f3f0e6 fffbeb 1f1f1f 644ac9 14710a 036a96 a34d14 644ac9 cb3a2a 036a96", "1e1f29/21222c 282a36 f8f8f2 bd93f9 50fa7b 8be9fd ffb86c bd93f9 ff79c6 8be9fd"),
  classic("Gruvbox", ["#fabd2f", "#fe8019"], "ebdbb2/f2e5bc fbf1c7 3c3836 af3a03 79740e 076678 b57614 8f3f71 9d0006 427b58", "1d2021/242321 282828 ebdbb2 fe8019 b8bb26 83a598 fabd2f d3869b fb4934 8ec07c"),
  classic("Solarized", ["#268bd2", "#2aa198"], "e6dfca/eee8d5 fdf6e3 586e75 268bd2 859900 268bd2 b58900 6c71c4 dc322f 2aa198", "00212b/073642 002b36 a9b7b7 268bd2 a3b51f 4aa7e6 d9a71a 8f94e0 f0645f 2fbdb2"),
  classic("Everforest", ["#a7c080", "#7fbbb3"], "efebd4/f4f0d9 fdf6e3 5c6a72 6f8a00 8da101 3a94c5 dfa000 df69ba f85552 35a77c", "232a2e/272f33 2d353b d3c6aa a7c080 a7c080 7fbbb3 dbbc7f d699b6 e67e80 83c092"),
  classic("Kanagawa", ["#7e9cd8", "#957fb8"], "e4d794/e7dba0 f2ecbc 545464 4d699b 6f894e 4d699b cc6d00 624c83 c84053 597b75", "16161d/1a1a22 1f1f28 dcd7ba 7e9cd8 98bb6c 7fb4ca ffa066 957fb8 e46876 7aa89f"),
  classic("One", ["#61afef", "#c678dd"], "eaeaeb/f0f0f1 fafafa 383a42 4078f2 50a14f 4078f2 c18401 a626a4 e45649 0184bc", "1f2329/21252b 282c34 c5cad3 61afef 98c379 61afef d19a66 c678dd e06c75 56b6c2"),
];
