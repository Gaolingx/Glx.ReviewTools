import { execSync } from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { readState, statePath } from './global-setup';

export default async function globalTeardown(): Promise<void> {
  if (!fs.existsSync(statePath)) return;
  const state = readState();
  for (const pid of [state.serverPid, state.receiverPid]) {
    if (!pid) continue;
    try {
      if (process.platform === 'win32') {
        execSync(`taskkill /PID ${pid} /T /F`, { stdio: 'ignore' });
      } else {
        process.kill(pid);
      }
    } catch {
      /* 进程已经退出 */
    }
  }
  if (process.env.E2E_KEEP === '1') return;
  for (const dir of [state.workspace, state.source, state.receiveRoot]) {
    try {
      fs.rmSync(dir, { recursive: true, force: true });
    } catch {
      /* 忽略清理失败 */
    }
  }
  fs.rmSync(statePath, { force: true });
  const reportDir = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..', 'test-results');
  if (fs.existsSync(reportDir)) {
    fs.rmSync(reportDir, { recursive: true, force: true });
  }
}
