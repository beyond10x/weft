// The fonts the harness's browser sees, the same on every machine. Chromium on Linux finds fonts
// through fontconfig, so the result of a layout check depended on the host's fonts: a machine with
// Inter installed laid out the consoles' first family, the forge's runner (no Inter) its fallback,
// DejaVu Sans, about 10 % wider, and a value that fitted here ran 4 px past its box there.
// `pinnedFonts` writes a fontconfig file that names only the fonts committed in `ux/fonts/`
// (DejaVu Sans and DejaVu Sans Mono 2.37, the forge's own fallback, licence in `ux/fonts/LICENSE`),
// maps the generic families to them and fixes the rendering settings; the Playwright configs hand
// it to the browser as FONTCONFIG_FILE. No system font and no system fontconfig rule is read.

import { mkdirSync, readFileSync, renameSync, writeFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

/** The committed font files. */
export const FONTS = join(dirname(fileURLToPath(import.meta.url)), 'fonts');

const xml = (s: string) => s.replace(/&/g, '&amp;').replace(/</g, '&lt;');

/** The fontconfig file for `FONTS`, its cache under `out`. */
export function fontsConf(out: string): string {
  const alias = (generic: string, family: string) =>
    `  <alias binding="same"><family>${generic}</family><prefer><family>${family}</family></prefer></alias>`;
  const set = (name: string, value: string) => `    <edit name="${name}" mode="assign">${value}</edit>`;
  return [
    '<?xml version="1.0"?>',
    '<!DOCTYPE fontconfig SYSTEM "urn:fontconfig:fonts.dtd">',
    '<fontconfig>',
    `  <dir>${xml(FONTS)}</dir>`,
    `  <cachedir>${xml(join(out, 'cache'))}</cachedir>`,
    alias('sans-serif', 'DejaVu Sans'),
    alias('system-ui', 'DejaVu Sans'),
    alias('serif', 'DejaVu Sans'),
    alias('monospace', 'DejaVu Sans Mono'),
    '  <match target="font">',
    set('antialias', '<bool>true</bool>'),
    set('hinting', '<bool>true</bool>'),
    set('hintstyle', '<const>hintslight</const>'),
    set('autohint', '<bool>false</bool>'),
    set('rgba', '<const>none</const>'),
    set('embeddedbitmap', '<bool>false</bool>'),
    '  </match>',
    '</fontconfig>',
    '',
  ].join('\n');
}

/**
 * Writes the fontconfig file under `out` (atomically, and only when it changed: every worker
 * evaluates the config) and returns the browser's environment with FONTCONFIG_FILE pointing at it.
 */
export function pinnedFonts(out: string): Record<string, string> {
  const file = join(out, 'fonts.conf');
  const want = fontsConf(out);
  let have = '';
  try {
    have = readFileSync(file, 'utf8');
  } catch {
    // not written yet
  }
  if (have !== want) {
    mkdirSync(out, { recursive: true });
    const next = `${file}.${process.pid}`;
    writeFileSync(next, want);
    renameSync(next, file);
  }
  const env: Record<string, string> = {};
  for (const [k, v] of Object.entries(process.env)) if (v !== undefined) env[k] = v;
  env.FONTCONFIG_FILE = file;
  return env;
}
