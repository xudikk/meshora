export interface BuildResult {
  ok: boolean;
  /** short text report: size, triangles, warnings, or the error with its line */
  report: string;
  info: Record<string, unknown>;
  /** the model as .glb bytes (empty on error) */
  glb: Buffer;
  /** PNG preview when `preview` was asked for */
  png: Buffer | null;
  /** lighter copies: "mid" and "far" with a phone profile, "lod1"... with `lods` */
  lods: { name: string; glb: Buffer }[];
  /** SVG drawing (front, top, right and iso views, sizes in mm) when `svg` was asked for */
  svg?: string;
  /** STEP (AP214) CAD file, one solid per part, when `step` was asked for */
  step?: string;
}
export function build(script: string, opts?: { preview?: boolean; view?: "iso" | "front" | "side" | "back" | "top" | "grid"; textures?: boolean; profile?: "full" | "web" | "phone" | "phone-web"; ktx2?: boolean; lods?: number; pose?: string; svg?: boolean; step?: boolean }): BuildResult;
export function reference(): string;
export function cheatsheet(): string;
/** Ready models: without a name the list, with a name that script (null when there is none). */
export function library(name?: string): string | null;
/** Load a photo texture library folder (manifest.json plus <set>/color.jpg, normal.jpg, ...). Returns the set names. */
export function loadTextures(dir: string): string[];
/** Download the CC0 photo texture library (about 35 MB) into dir (default ~/.meshora/textures). */
export function downloadTextures(dir?: string, log?: (set: string) => void): Promise<string>;
/** Folders searched automatically for the texture library. */
export function textureDirs(): string[];
