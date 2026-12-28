#!/usr/bin/env node

import { execFileSync } from 'node:child_process';
import fs from 'node:fs';
import { createRequire } from 'node:module';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const scriptDir = path.dirname(fileURLToPath(import.meta.url));
const repoRoot = path.resolve(scriptDir, '..');
const tauriDir = path.resolve(repoRoot, 'crates', 'toprail-tauri');
const desktopPkgJson = path.resolve(repoRoot, 'apps', 'desktop', 'package.json');
const args = process.argv.slice(2);

if (args[0] === 'dev') {
  const hookBin = path.resolve(
    repoRoot,
    process.env.CARGO_TARGET_DIR || 'target',
    'debug',
    process.platform === 'win32' ? 'toprail-hook.exe' : 'toprail-hook',
  );
  let hookReady = false;
  try {
    fs.accessSync(hookBin, fs.constants.X_OK);
    hookReady = fs.statSync(hookBin).size > 0;
  } catch {
    // Missing or restored without its executable bit.
  }
  if (!hookReady) {
    try {
      execFileSync('cargo', ['build', '--package', 'toprail-hook-cli'], {
        cwd: repoRoot,
        stdio: 'inherit',
      });
    } catch {
      // Non-fatal in dev mode; Hook Doctor will report if the binary is missing.
    }
  }
}

process.chdir(tauriDir);

const require = createRequire(desktopPkgJson);
const cli = require('@tauri-apps/cli');

cli.run(args, 'npm run tauri').catch((err) => {
  cli.logError(err?.message ?? String(err));
  process.exit(1);
});
