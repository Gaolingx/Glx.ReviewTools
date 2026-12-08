import { execSync } from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { readState, statePath } from './global-setup';

export default async function globalTeardown(): Promise<void> {
  const staticServer = (globalThis as { __glxStaticServer?: { close: () => void } })
    .__glxStaticServer;
  if (staticServer) staticServer.close();

  if (!fs.existsSync(statePath)) return;
  const state = readState();
  for (const pid of [state.serverPid, state.receiverPid, state.receiverUiPid]) {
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
  for (const dir of [
    state.workspace,
    state.source,
    state.receiveRoot,
    state.serverData,
    state.receiverData,
    state.receiverUiReceiveRoot,
    state.receiverUiData,
  ]) {
    try {
      fs.rmSync(dir, { recursive: true, force: true });
    } catch {
      /* 忽略清理失败 */
    }
  }
  // 界面检查用例会临时切换到另一个工作区，这里一并清理
  const parent = path.dirname(state.workspace);
  if (fs.existsSync(parent)) {
    for (const entry of fs.readdirSync(parent)) {
      if (entry.startsWith('glx-ui-workspace-')) {
        try {
          fs.rmSync(path.join(parent, entry), { recursive: true, force: true });
        } catch {
          /* 忽略清理失败 */
        }
      }
    }
  }
  fs.rmSync(statePath, { force: true });
  const reportDir = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..', 'test-results');
  if (fs.existsSync(reportDir)) {
    fs.rmSync(reportDir, { recursive: true, force: true });
  }
}
