#!/usr/bin/env node
/**
 * Toprail i18n verification script.
 *
 * Runs directly on Node.js >= 22.6 / 23 with zero external dependencies:
 *   node scripts/check-i18n.ts
 *   node scripts/check-i18n.ts --require-all
 *   node scripts/check-i18n.ts --dir path/to/locales
 *
 * Verifies every `*.json` locale file against `en.json`:
 *  1. Valid UTF-8 JSON object at root.
 *  2. 100% key parity (no missing keys, no orphan keys, no object/string mismatches).
 *  3. Every leaf translation value is a non-empty string.
 *  4. Identical `{{var}}` interpolation placeholder sets per key (and no malformed braces).
 */

import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const EXPECTED_LOCALES = [
  'en',
  'zh-CN',
  'zh-TW',
  'ja',
  'ko',
  'de',
  'fr',
  'es',
  'pt-BR',
  'ru',
] as const;

interface CliOptions {
  localesDir: string;
  requireAll: boolean;
}

interface FlattenResult {
  entries: Map<string, string>;
  errors: string[];
}

function parseArgs(argv: string[]): CliOptions {
  const scriptDir = path.dirname(fileURLToPath(import.meta.url));
  let localesDir = path.resolve(scriptDir, '..', 'apps', 'desktop', 'src', 'locales');
  let requireAll = false;

  for (let i = 0; i < argv.length; i += 1) {
    const arg = argv[i];
    if (arg === '--require-all') {
      requireAll = true;
    } else if (arg === '--dir') {
      const next = argv[i + 1];
      if (!next) {
        console.error('Error: --dir requires a path argument.');
        process.exit(1);
      }
      localesDir = path.resolve(process.cwd(), next);
      i += 1;
    } else if (arg === '--help' || arg === '-h') {
      console.log(
        [
          'Usage: node scripts/check-i18n.ts [options]',
          '',
          'Options:',
          '  --dir <path>    Directory containing locale *.json files (default: apps/desktop/src/locales)',
          '  --require-all   Fail unless all 10 planned locales exist on disk',
          '  -h, --help      Show this help message',
        ].join('\n'),
      );
      process.exit(0);
    } else {
      console.error(`Error: Unknown option "${arg}". Use --help for usage.`);
      process.exit(1);
    }
  }

  return { localesDir, requireAll };
}

function isPlainObject(value: unknown): value is Record<string, unknown> {
  return typeof value === 'object' && value !== null && !Array.isArray(value);
}

function flattenLocale(root: unknown, localeName: string): FlattenResult {
  const entries = new Map<string, string>();
  const errors: string[] = [];

  if (!isPlainObject(root)) {
    errors.push(`[${localeName}] Root JSON value must be an object.`);
    return { entries, errors };
  }

  const walk = (node: Record<string, unknown>, prefix: string): void => {
    const keys = Object.keys(node);
    if (keys.length === 0 && prefix !== '') {
      errors.push(`[${localeName}] Key "${prefix}" is an empty object.`);
      return;
    }

    for (const key of keys) {
      if (key.trim() === '') {
        errors.push(`[${localeName}] Encountered an empty key under "${prefix || '<root>'}".`);
        continue;
      }

      const fullKey = prefix ? `${prefix}.${key}` : key;
      const value = node[key];

      if (typeof value === 'string') {
        if (value.trim().length === 0) {
          errors.push(`[${localeName}] Key "${fullKey}" must be a non-empty string.`);
        }
        entries.set(fullKey, value);
      } else if (isPlainObject(value)) {
        walk(value, fullKey);
      } else {
        const valueType = Array.isArray(value) ? 'array' : value === null ? 'null' : typeof value;
        errors.push(
          `[${localeName}] Key "${fullKey}" has invalid type "${valueType}" (expected string or nested object).`,
        );
      }
    }
  };

  walk(root, '');
  return { entries, errors };
}

function extractPlaceholders(
  text: string,
  localeName: string,
  key: string,
): { placeholders: Set<string>; errors: string[] } {
  const placeholders = new Set<string>();
  const errors: string[] = [];

  // Validate balanced {{ ... }} tokens.
  const withoutValid = text.replace(/\{\{\s*([a-zA-Z0-9_.-]+)\s*\}\}/g, (_match, name: string) => {
    placeholders.add(name);
    return '';
  });

  if (withoutValid.includes('{{') || withoutValid.includes('}}')) {
    errors.push(
      `[${localeName}] Key "${key}" contains malformed interpolation braces in: ${JSON.stringify(text)}`,
    );
  }

  return { placeholders, errors };
}

function setsEqual(a: Set<string>, b: Set<string>): boolean {
  if (a.size !== b.size) return false;
  for (const item of a) {
    if (!b.has(item)) return false;
  }
  return true;
}

function formatSet(s: Set<string>): string {
  const sorted = [...s].sort();
  return sorted.length === 0 ? '(none)' : sorted.map((v) => `{{${v}}}`).join(', ');
}

function loadLocaleJson(filePath: string, localeName: string): { data: unknown; error?: string } {
  let raw: string;
  try {
    raw = fs.readFileSync(filePath, 'utf8');
  } catch (err) {
    return {
      data: null,
      error: `[${localeName}] Failed to read file "${filePath}": ${(err as Error).message}`,
    };
  }

  try {
    const parsed: unknown = JSON.parse(raw);
    return { data: parsed };
  } catch (err) {
    return {
      data: null,
      error: `[${localeName}] Invalid JSON in "${filePath}": ${(err as Error).message}`,
    };
  }
}

function main(): void {
  const { localesDir, requireAll } = parseArgs(process.argv.slice(2));

  if (!fs.existsSync(localesDir) || !fs.statSync(localesDir).isDirectory()) {
    console.error(`Error: Locales directory not found: ${localesDir}`);
    process.exit(1);
  }

  const files = fs
    .readdirSync(localesDir)
    .filter((file) => file.endsWith('.json'))
    .sort();

  if (!files.includes('en.json')) {
    console.error(`Error: Canonical source locale "en.json" not found in ${localesDir}`);
    process.exit(1);
  }

  const allErrors: string[] = [];
  const localeSummaries: Array<{ locale: string; keys: number; status: string }> = [];

  if (requireAll) {
    for (const expected of EXPECTED_LOCALES) {
      if (!files.includes(`${expected}.json`)) {
        allErrors.push(`[missing-file] Expected locale file "${expected}.json" not found in ${localesDir}`);
      }
    }
  }

  // Parse and validate canonical `en.json`.
  const enPath = path.join(localesDir, 'en.json');
  const enLoaded = loadLocaleJson(enPath, 'en');
  if (enLoaded.error) {
    console.error(enLoaded.error);
    process.exit(1);
  }

  const enFlat = flattenLocale(enLoaded.data, 'en');
  allErrors.push(...enFlat.errors);

  if (enFlat.entries.size === 0) {
    allErrors.push('[en] Canonical locale "en.json" contains zero translation keys.');
  }

  const enPlaceholders = new Map<string, Set<string>>();
  for (const [key, value] of enFlat.entries) {
    const extracted = extractPlaceholders(value, 'en', key);
    enPlaceholders.set(key, extracted.placeholders);
    allErrors.push(...extracted.errors);
  }

  localeSummaries.push({
    locale: 'en',
    keys: enFlat.entries.size,
    status: enFlat.errors.length === 0 ? 'canonical' : 'failed',
  });

  // Validate every other locale file against `en.json`.
  for (const file of files) {
    if (file === 'en.json') continue;

    const localeName = file.slice(0, -'.json'.length);
    const filePath = path.join(localesDir, file);
    const loaded = loadLocaleJson(filePath, localeName);

    if (loaded.error) {
      allErrors.push(loaded.error);
      localeSummaries.push({ locale: localeName, keys: 0, status: 'invalid-json' });
      continue;
    }

    const flat = flattenLocale(loaded.data, localeName);
    const localeErrors: string[] = [...flat.errors];

    // Check for missing keys (in en.json, missing from target).
    for (const key of enFlat.entries.keys()) {
      if (!flat.entries.has(key)) {
        localeErrors.push(`[${localeName}] Missing key: "${key}"`);
      }
    }

    // Check for orphan keys (in target, absent from en.json).
    for (const key of flat.entries.keys()) {
      if (!enFlat.entries.has(key)) {
        localeErrors.push(`[${localeName}] Orphan key (not in en.json): "${key}"`);
      }
    }

    // Check placeholder parity for every shared key.
    for (const [key, value] of flat.entries) {
      const expectedVars = enPlaceholders.get(key);
      if (!expectedVars) continue;

      const actual = extractPlaceholders(value, localeName, key);
      localeErrors.push(...actual.errors);

      if (!setsEqual(expectedVars, actual.placeholders)) {
        localeErrors.push(
          `[${localeName}] Placeholder mismatch for "${key}": expected ${formatSet(expectedVars)}, got ${formatSet(actual.placeholders)}`,
        );
      }
    }

    allErrors.push(...localeErrors);
    localeSummaries.push({
      locale: localeName,
      keys: flat.entries.size,
      status: localeErrors.length === 0 ? 'ok' : `${localeErrors.length} error(s)`,
    });
  }

  console.log(`Toprail i18n check (${localesDir})`);
  console.log(`Canonical keys (en.json): ${enFlat.entries.size}`);
  for (const row of localeSummaries) {
    console.log(`  - ${row.locale.padEnd(8)} ${String(row.keys).padStart(4)} keys  [${row.status}]`);
  }

  if (allErrors.length > 0) {
    console.error(`\nFound ${allErrors.length} i18n error(s):`);
    for (const err of allErrors) {
      console.error(`  x ${err}`);
    }
    process.exit(1);
  }

  console.log(`\nOK: ${localeSummaries.length} locale file(s) passed 100% key and placeholder parity.`);
}

main();
