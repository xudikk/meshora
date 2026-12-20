export interface BuildResult {
  ok: boolean;
  /** short text report: size, triangles, warnings, or the error with its line */
  report: string;
  info: Record<string, unknown>;
  /** the model as .glb bytes (empty on error) */
  glb: Buffer;
  /** PNG preview when `preview` was asked for */
  png: Buffer | null;
}
export function build(script: string, opts?: { preview?: boolean; view?: "iso" | "front" | "side" | "back" | "top" | "grid"; textures?: boolean }): BuildResult;
export function reference(): string;
export function cheatsheet(): string;
/** Load a photo texture library folder (manifest.json plus <set>/color.jpg, normal.jpg, ...). Returns the set names. */
export function loadTextures(dir: string): string[];
/** Download the CC0 photo texture library (about 35 MB) into dir (default ~/.meshora/textures). */
export function downloadTextures(dir?: string, log?: (set: string) => void): Promise<string>;
/** Folders searched automatically for the texture library. */
export function textureDirs(): string[];
