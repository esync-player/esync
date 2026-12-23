// A small picture of each of eSync's own visualizers, for lists. The files
// are named after the visualizer ("eSync · Koi in Oil" is koi-in-oil.jpg);
// one that has no picture yet just shows black.
const files = import.meta.glob<string>("./stills/*.jpg", { eager: true, query: "?url", import: "default" });

/** The visualizer's name without "eSync · ". */
export const shortName = (n: string) => n.replace(/^eSync · /, "");

export function stillOf(name: string): string | undefined {
  const slug = name.replace(/^eSync · /, "").normalize("NFD").replace(/[\u0300-\u036f]/g, "").toLowerCase().replace(/[^a-z0-9]+/g, "-");
  return files[`./stills/${slug}.jpg`];
}
