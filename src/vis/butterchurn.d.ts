declare module "butterchurn" {
  export interface Visualizer {
    loadPreset(preset: object, blendTime: number): void;
    setRendererSize(width: number, height: number, opts?: { pixelRatio?: number; textureRatio?: number }): void;
    render(opts?: { audioLevels?: { timeByteArray: Uint8Array; timeByteArrayL: Uint8Array; timeByteArrayR: Uint8Array }; elapsedTime?: number }): void;
  }
  const butterchurn: {
    createVisualizer(ctx: AudioContext, canvas: HTMLCanvasElement, opts: { width: number; height: number; pixelRatio?: number; textureRatio?: number }): Visualizer;
  };
  export default butterchurn;
}
declare module "butterchurn-presets" {
  const p: { getPresets(): Record<string, object> };
  export default p;
}
declare module "butterchurn-presets/lib/butterchurnPresetsExtra.min.js" {
  const p: { getPresets(): Record<string, object> };
  export default p;
}
declare module "butterchurn-presets/lib/butterchurnPresetsExtra2.min.js" {
  const p: { getPresets(): Record<string, object> };
  export default p;
}
declare module "butterchurn-presets/lib/butterchurnPresetsMD1.min.js" {
  const p: { getPresets(): Record<string, object> };
  export default p;
}
