// The seven note colours (same set as the colour menu of a sticky note).
export interface Colour {
  name: string;
  body: string;
  bar: string;
  sw: string;
  dark: boolean;
}

export const COLOURS: Colour[] = [
  { name: "Yellow", body: "#fff4c4", bar: "#f9e98a", sw: "#f7e87a", dark: false },
  { name: "Green", body: "#ddf6d3", bar: "#b3ea9f", sw: "#a5e89c", dark: false },
  { name: "Pink", body: "#fddcef", bar: "#f8abd9", sw: "#f7a8d8", dark: false },
  { name: "Purple", body: "#eddcfb", bar: "#d9b6f8", sw: "#d6b4f7", dark: false },
  { name: "Blue", body: "#d8eefc", bar: "#a7ddff", sw: "#a4dcff", dark: false },
  { name: "Grey", body: "#f1f1f1", bar: "#e2e2e2", sw: "#e0e0e0", dark: false },
  { name: "Charcoal", body: "#3e3e3e", bar: "#2c2c2c", sw: "#707070", dark: true },
];

export const colourAt = (i: number): Colour => COLOURS[i] ?? COLOURS[0];
