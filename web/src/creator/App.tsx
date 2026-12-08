import { createContext, useCallback, useContext, useEffect, useMemo, useRef, useState } from 'react';
import { FolderOpen, Laptop, Smartphone, Sparkles } from 'lucide-react';
import { ApiClient, errorMessage } from '../shared/api';
import { desktopServerInfo, isDesktop, openPath, tokenFromLocation } from '../shared/bridge';
import { Button, Card, Loading, Notice } from '../shared/components';
import { humanBytes } from '../shared/format';
import type { Device, Project, ServerStatus } from '../shared/types';
import { DevicesView } from './views/DevicesView';
import { ProjectDetail } from './views/ProjectDetail';
import { ProjectsView } from './views/ProjectsView';
import { WorkspaceView } from './views/WorkspaceView';

interface Toast {
  id: number;
  message: string;
  tone: 'mint' | 'error' | 'indigo';
}

interface AppContextValue {
  api: ApiClient;
  status: ServerStatus | null;
  projects: Project[];
  devices: Device[];
  ready: boolean;
  refreshStatus: () => Promise<void>;
  refreshProjects: () => Promise<void>;
  refreshDevices: () => Promise<void>;
  notify: (message: string, tone?: Toast['tone']) => void;
}

const AppContext = createContext<AppContextValue | null>(null);

export function useApp(): AppContextValue {
  const value = useContext(AppContext);
  if (!value) throw new Error('AppContext 未初始化');
  return value;
}

function useHashRoute() {
  const [hash, setHash] = useState(() => window.location.hash.replace(/^#/, '') || '/projects');
  useEffect(() => {
    const onChange = () => setHash(window.location.hash.replace(/^#/, '') || '/projects');
    window.addEventListener('hashchange', onChange);
    return () => window.removeEventListener('hashchange', onChange);
  }, []);
  const navigate = useCallback((to: string) => {
    window.location.hash = to;
  }, []);
  const [pathPart, queryPart] = hash.split('?');
  return { path: pathPart || '/projects', query: new URLSearchParams(queryPart ?? ''), navigate };
}

export default function App() {
  const [api, setApi] = useState<ApiClient | null>(null);
  const [status, setStatus] = useState<ServerStatus | null>(null);
  const [projects, setProjects] = useState<Project[]>([]);
  const [devices, setDevices] = useState<Device[]>([]);
  const [ready, setReady] = useState(false);
  const [bootError, setBootError] = useState<string | null>(null);
  const [manualToken, setManualToken] = useState('');
  const [toasts, setToasts] = useState<Toast[]>([]);
  const toastId = useRef(0);
  const route = useHashRoute();

  const notify = useCallback((message: string, tone: Toast['tone'] = 'indigo') => {
    const id = ++toastId.current;
    setToasts((current) => [...current, { id, message, tone }]);
    window.setTimeout(() => {
      setToasts((current) => current.filter((toast) => toast.id !== id));
    }, 5000);
  }, []);

  useEffect(() => {
    let cancelled = false;
    async function boot() {
      try {
        const info = await desktopServerInfo();
        if (cancelled) return;
        if (info) {
          setApi(new ApiClient(info.baseUrl, info.token));
          return;
        }
        const token = tokenFromLocation() ?? window.localStorage.getItem('glx.creator.token');
        if (token) {
          setApi(new ApiClient(window.location.origin, token));
        } else {
          setBootError('missing-token');
        }
      } catch (error) {
        setBootError(errorMessage(error));
      }
    }
    boot();
    return () => {
      cancelled = true;
    };
  }, []);

  const refreshStatus = useCallback(async () => {
    if (!api) return;
    const next = await api.get<ServerStatus>('/api/admin/status');
    setStatus(next);
  }, [api]);

  const refreshProjects = useCallback(async () => {
    if (!api) return;
    const list = await api.get<Project[]>('/api/projects');
    setProjects(list);
  }, [api]);

  const refreshDevices = useCallback(async () => {
    if (!api) return;
    const list = await api.get<Device[]>('/api/devices');
    setDevices(list);
  }, [api]);

  useEffect(() => {
    if (!api) return;
    const client = api;
    let cancelled = false;
    async function load() {
      try {
        const nextStatus = await client.get<ServerStatus>('/api/admin/status');
        if (cancelled) return;
        setStatus(nextStatus);
        // 还没有工作区时，项目与设备列表本来就为空，不需要请求也不会报错。
        if (nextStatus.workspace) {
          await Promise.all([refreshProjects(), refreshDevices()]);
        }
      } catch (error) {
        if (!cancelled) notify(errorMessage(error), 'error');
      } finally {
        if (!cancelled) setReady(true);
      }
    }
    load();
    const quiet = (promise: Promise<unknown>) => promise.catch(() => undefined);
    const unsubscribe = client.subscribe('/api/events', (event) => {
      if (event.kind.startsWith('device')) {
        quiet(refreshDevices());
      } else if (event.kind.startsWith('version') || event.kind.startsWith('comment')) {
        quiet(refreshProjects());
        window.dispatchEvent(new CustomEvent('glx:version-changed', { detail: event }));
      } else if (event.kind.startsWith('delivery')) {
        window.dispatchEvent(new CustomEvent('glx:delivery-changed', { detail: event }));
      }
    });
    const timer = window.setInterval(() => {
      quiet(refreshDevices());
    }, 15000);
    return () => {
      cancelled = true;
      unsubscribe();
      window.clearInterval(timer);
    };
  }, [api, refreshDevices, refreshProjects, refreshStatus, notify]);

  const contextValue = useMemo<AppContextValue | null>(
    () =>
      api
        ? {
            api,
            status,
            projects,
            devices,
            ready,
            refreshStatus,
            refreshProjects,
            refreshDevices,
            notify,
          }
        : null,
    [api, status, projects, devices, ready, refreshStatus, refreshProjects, refreshDevices, notify],
  );

  if (bootError === 'missing-token') {
    return (
      <div className="page" style={{ maxWidth: 520, paddingTop: 96 }}>
        <Card className="stack">
          <h1>需要创作者凭证</h1>
          <p className="muted">
            这个页面需要在创作者程序中打开。如果你在浏览器里直接访问，请粘贴程序里显示的创作者凭证。
          </p>
          <input
            className="input"
            placeholder="粘贴创作者凭证"
            value={manualToken}
            onChange={(event) => setManualToken(event.target.value)}
          />
          <Button
            onClick={() => {
              if (!manualToken.trim()) return;
              window.localStorage.setItem('glx.creator.token', manualToken.trim());
              setBootError(null);
              setApi(new ApiClient(window.location.origin, manualToken.trim()));
            }}
          >
            进入创作者页面
          </Button>
        </Card>
      </div>
    );
  }

  if (bootError) {
    return (
      <div className="page" style={{ maxWidth: 520, paddingTop: 96 }}>
        <Card className="stack">
          <h1>无法启动创作者页面</h1>
          <Notice tone="error">{bootError}</Notice>
          <Button onClick={() => window.location.reload()}>重新加载</Button>
        </Card>
      </div>
    );
  }

  if (!contextValue) {
    return (
      <div className="page">
        <Loading label="正在连接提审服务…" />
      </div>
    );
  }

  const projectMatch = route.path.match(/^\/projects\/([^/]+)$/);
  const activeTab = route.query.get('tab') ?? 'submit';

  return (
    <AppContext.Provider value={contextValue}>
      <div className="page">
        <TopBar />
        {!ready ? <Loading /> : null}
        {ready && route.path === '/workspace' ? <WorkspaceView /> : null}
        {ready && route.path === '/projects' ? <ProjectsView /> : null}
        {ready && route.path === '/devices' ? <DevicesView /> : null}
        {ready && projectMatch ? (
          <ProjectDetail projectId={projectMatch[1]} tab={activeTab} />
        ) : null}
      </div>
      <div
        style={{
          position: 'fixed',
          right: 24,
          bottom: 24,
          display: 'flex',
          flexDirection: 'column',
          gap: 12,
          zIndex: 60,
        }}
      >
        {toasts.map((toast) => (
          <div
            key={toast.id}
            className="card card-compact"
            style={{
              padding: '14px 20px',
              minWidth: 260,
              borderLeft: `4px solid ${
                toast.tone === 'error' ? '#ec4899' : toast.tone === 'mint' ? '#10b981' : '#6366f1'
              }`,
            }}
          >
            {toast.message}
          </div>
        ))}
      </div>
    </AppContext.Provider>
  );
}

function TopBar() {
  const { status, devices, projects } = useApp();
  const route = useHashRoute();
  const pendingDevices = devices.filter((d) => d.status === 'pending').length;
  const workspace = status?.workspace;

  const tabs = [
    { path: '/projects', label: '项目', icon: <Sparkles size={18} /> },
    { path: '/devices', label: '设备', icon: <Smartphone size={18} />, badge: pendingDevices },
    { path: '/workspace', label: '工作区', icon: <FolderOpen size={18} /> },
  ];

  return (
    <div className="row-between" style={{ alignItems: 'center' }}>
      <div className="row" style={{ gap: 12 }}>
        <span className="chip chip-lg" aria-hidden>
          <Laptop size={26} />
        </span>
        <div>
          <div style={{ fontSize: 20, fontWeight: 600 }}>提审工作台</div>
          <div className="small muted">
            {workspace
              ? `工作区：${workspace.name} · ${projects.length} 个项目 · 可用 ${humanBytes(workspace.free_bytes)}`
              : '还没有选择工作区'}
          </div>
        </div>
      </div>
      <div className="row" style={{ gap: 8 }}>
        {tabs.map((tab) => {
          const active =
            route.path === tab.path || (tab.path === '/projects' && route.path.startsWith('/projects/'));
          return (
            <Button
              key={tab.path}
              data-testid={`nav-${tab.path.replace('/', '')}`}
              variant={active ? 'primary' : 'secondary'}
              size="small"
              onClick={() => route.navigate(tab.path)}
            >
              {tab.icon}
              {tab.label}
              {tab.badge ? <span className="tag">{tab.badge} 个待授权</span> : null}
            </Button>
          );
        })}
        {workspace && isDesktop() ? (
          <Button variant="ghost" size="small" onClick={() => openPath(workspace.path)}>
            打开工作区文件夹
          </Button>
        ) : null}
      </div>
    </div>
  );
}
