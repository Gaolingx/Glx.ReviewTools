/**
 * 桌面端（创作者 / 接收端）桥接层。
 * 在 Tauri 窗口内运行时使用原生能力；在普通浏览器中运行时回退到服务端提供的图形化选择器。
 */

type Invoke = (command: string, args?: Record<string, unknown>) => Promise<unknown>;

interface TauriGlobal {
  core?: { invoke?: Invoke };
}

function tauriInvoke(): Invoke | null {
  const global = window as unknown as { __TAURI__?: TauriGlobal };
  const invoke = global.__TAURI__?.core?.invoke;
  return typeof invoke === 'function' ? invoke : null;
}

export function isDesktop(): boolean {
  return tauriInvoke() !== null;
}

export interface DesktopServerInfo {
  baseUrl: string;
  token: string;
}

export async function desktopServerInfo(): Promise<DesktopServerInfo | null> {
  const invoke = tauriInvoke();
  if (!invoke) return null;
  const info = (await invoke('get_server_info')) as DesktopServerInfo;
  return info;
}

export async function pickFolder(title: string): Promise<string | null> {
  const invoke = tauriInvoke();
  if (!invoke) return null;
  const result = (await invoke('pick_folder', { title })) as string | null;
  return result ?? null;
}

export async function pickFiles(title: string): Promise<string[]> {
  const invoke = tauriInvoke();
  if (!invoke) return [];
  const result = (await invoke('pick_files', { title })) as string[] | null;
  return result ?? [];
}

export async function openPath(path: string): Promise<void> {
  const invoke = tauriInvoke();
  if (!invoke) return;
  await invoke('open_path', { path });
}

export async function openExternal(url: string): Promise<void> {
  const invoke = tauriInvoke();
  if (!invoke) {
    window.open(url, '_blank', 'noopener');
    return;
  }
  await invoke('open_url', { url });
}

/** 浏览器模式下，创作者凭证来自地址栏参数（桌面端不需要）。 */
export function tokenFromLocation(): string | null {
  const params = new URLSearchParams(window.location.search);
  const fromQuery = params.get('token');
  if (fromQuery) return fromQuery;
  const hash = window.location.hash.replace(/^#/, '');
  const hashParams = new URLSearchParams(hash.split('?')[1] ?? '');
  return hashParams.get('token');
}
