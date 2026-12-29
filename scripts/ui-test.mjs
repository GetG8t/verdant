// Runs Vitest from a semicolon-free temporary copy of ui/ (same path issue as
// ui-build.mjs: Vitest resolves setup/test files through real paths).
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { spawnSync } from 'node:child_process';
import { fileURLToPath } from 'node:url';

const scriptDir = path.dirname(fileURLToPath(import.meta.url));
const repoRoot = path.resolve(scriptDir, '..');
const uiDir = path.join(repoRoot, 'ui');
const nodeModules = path.join(uiDir, 'node_modules');
const staging = fs.mkdtempSync(path.join(os.tmpdir(), 'verdant-ui-test-'));
const junction = path.join(staging, 'node_modules');
let linked = false;

function cleanup() {
  try {
    if (linked) fs.rmdirSync(junction);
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
  for (const file of ['index.html', 'package.json', 'tsconfig.json', 'vite.config.ts']) {
    const from = path.join(uiDir, file);
    if (fs.existsSync(from)) fs.copyFileSync(from, path.join(staging, file));
  }
  fs.cpSync(path.join(uiDir, 'src'), path.join(staging, 'src'), { recursive: true });
  const vitestBin = path.join(nodeModules, 'vitest', 'vitest.mjs');
  const args = [vitestBin, 'run', ...process.argv.slice(2)];
  const result = spawnSync(process.execPath, args, { cwd: staging, stdio: 'inherit', env: { ...process.env } });
  process.exitCode = result.status ?? 1;
} finally {
  cleanup();
}
