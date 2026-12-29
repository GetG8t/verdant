// Builds the SolidJS UI from a short, semicolon-free temporary directory.
// Vite/Rollup resolves the HTML entry through its real path; when the repo
// lives in a folder containing ';' (as on some Windows machines) the build
// otherwise fails with an invalid absolute chunk name. The sources are copied
// to a temp folder, node_modules is junctioned read-only, and the output is
// written back to ui/dist.
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { spawnSync } from 'node:child_process';
import { fileURLToPath } from 'node:url';

const scriptDir = path.dirname(fileURLToPath(import.meta.url));
const repoRoot = path.resolve(scriptDir, '..');
const uiDir = path.join(repoRoot, 'ui');
const distDir = path.join(uiDir, 'dist');
const nodeModules = path.join(uiDir, 'node_modules');

if (!fs.existsSync(nodeModules)) {
  console.error('ui/node_modules is missing. Run "npm install" inside ui/ first.');
  process.exit(1);
}

const staging = fs.mkdtempSync(path.join(os.tmpdir(), 'verdant-ui-build-'));
const junction = path.join(staging, 'node_modules');
let linked = false;

function cleanup() {
  try {
    if (linked) {
      // Remove the junction itself, never the real node_modules target.
      fs.rmdirSync(junction);
    }
  } catch {
    /* ignore */
  }
  try {
    fs.rmSync(staging, { recursive: true, force: true });
  } catch {
    /* ignore */
  }
}

try {
  fs.symlinkSync(nodeModules, junction, process.platform === 'win32' ? 'junction' : 'dir');
  linked = true;

  for (const file of ['index.html', 'package.json', 'tsconfig.json', 'vite.config.ts', 'eslint.config.js']) {
    const from = path.join(uiDir, file);
    if (fs.existsSync(from)) fs.copyFileSync(from, path.join(staging, file));
  }
  fs.cpSync(path.join(uiDir, 'src'), path.join(staging, 'src'), { recursive: true });

  const viteBin = path.join(nodeModules, 'vite', 'bin', 'vite.js');
  const result = spawnSync(process.execPath, [viteBin, 'build', '--outDir', distDir, '--emptyOutDir'], {
    cwd: staging,
    stdio: 'inherit',
    env: { ...process.env, NODE_ENV: 'production' },
  });
  process.exitCode = result.status ?? 1;
} finally {
  cleanup();
}
