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
export function build(script: string, opts?: { preview?: boolean; view?: 'iso' | 'front' | 'side' | 'back' | 'top' | 'grid' }): BuildResult;
export function reference(): string;
export function cheatsheet(): string;
