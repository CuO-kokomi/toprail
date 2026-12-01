#!/usr/bin/env node

import { createRequire } from 'node:module';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const scriptDir = path.dirname(fileURLToPath(import.meta.url));
const repoRoot = path.resolve(scriptDir, '..');
const tauriDir = path.resolve(repoRoot, 'crates', 'toprail-tauri');
const desktopPkgJson = path.resolve(repoRoot, 'apps', 'desktop', 'package.json');

process.chdir(tauriDir);

const require = createRequire(desktopPkgJson);
const cli = require('@tauri-apps/cli');
const args = process.argv.slice(2);

cli.run(args, 'npm run tauri').catch((err) => {
  cli.logError(err?.message ?? String(err));
  process.exit(1);
});
