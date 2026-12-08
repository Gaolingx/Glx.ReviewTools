import { useCallback, useEffect, useMemo, useState } from 'react';
import { ClipboardCheck, LogOut, ShieldAlert, Smartphone } from 'lucide-react';
import { ApiClient, ApiError, errorMessage } from '../shared/api';
import { Button, Card, Loading, Notice } from '../shared/components';
import { detectPlatform } from '../shared/format';
import type { Device } from '../shared/types';
import { TasksView } from './views/TasksView';
import { VersionView } from './views/VersionView';

const TOKEN_KEY = 'glx.review.token';

export default function App() {
  const [token, setToken] = useState<string | null>(() => window.localStorage.getItem(TOKEN_KEY));
  const [device, setDevice] = useState<Device | null>(null);
  const [ready, setReady] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [connectionError, setConnectionError] = useState<string | null>(null);
  const [route, setRoute] = useState(() => window.location.hash.replace(/^#/, '') || '/tasks');

  // 客户端必须保持稳定，否则每次渲染都会新建一条事件流连接。
  const api = useMemo(
    () => (token ? new ApiClient(window.location.origin, token) : null),
    [token],
  );

  useEffect(() => {
    const onChange = () => setRoute(window.location.hash.replace(/^#/, '') || '/tasks');
    window.addEventListener('hashchange', onChange);
    return () => window.removeEventListener('hashchange', onChange);
  }, []);

  const loadSession = useCallback(async () => {
    if (!api) return;
    try {
      const session = await api.get<Device>('/api/review/session');
      setDevice(session);
      setError(null);
      setConnectionError(null);
    } catch (err) {
      // 凭证失效才需要重新加入；网络暂时中断时保留身份并自动重试。
      if (err instanceof ApiError && err.status === 401) {
        setError(errorMessage(err));
        setDevice(null);
      } else {
        setConnectionError(errorMessage(err));
      }
    } finally {
      setReady(true);
    }
  }, [api]);

  useEffect(() => {
    if (!api) {
      setReady(true);
      return;
    }
    loadSession();
    const unsubscribe = api.subscribe('/api/review/events', (event) => {
      if (event.kind.startsWith('device')) loadSession();
      window.dispatchEvent(new CustomEvent('glx:review-changed', { detail: event }));
    });
    const timer = window.setInterval(loadSession, 10000);
    return () => {
      unsubscribe();
      window.clearInterval(timer);
    };
  }, [api, loadSession]);

  if (!token) {
    return <JoinScreen onJoined={(next) => {
      window.localStorage.setItem(TOKEN_KEY, next);
      setToken(next);
      setReady(false);
    }} />;
  }

  if (!ready || (!device && connectionError && !error)) {
    return (
      <div className="page" style={{ maxWidth: 560 }}>
        <Card className="stack">
          <Loading label="正在连接创作者电脑…" />
          {connectionError ? (
            <Notice tone="amber">
              与创作者电脑的连接暂时中断（{connectionError}）。请确认手机和电脑在同一个 Wi-Fi，页面会自动重试。
            </Notice>
          ) : null}
        </Card>
      </div>
    );
  }

  if (error || !device) {
    return (
      <div className="page" style={{ maxWidth: 560 }}>
        <Card className="stack">
          <h1>连接已失效</h1>
          <Notice tone="error">{error ?? '这台设备的凭证已经失效。'}</Notice>
          <Button
            onClick={() => {
              window.localStorage.removeItem(TOKEN_KEY);
              setToken(null);
              setDevice(null);
              setError(null);
            }}
          >
            重新加入
          </Button>
        </Card>
      </div>
    );
  }

  if (device.status === 'pending') {
    return <WaitingScreen device={device} onLeave={() => {
      window.localStorage.removeItem(TOKEN_KEY);
      setToken(null);
      setDevice(null);
    }} />;
  }

  if (device.status !== 'authorized') {
    return (
      <div className="page" style={{ maxWidth: 560 }}>
        <Card className="stack">
          <h1>授权已取消</h1>
          <Notice tone="error">
            创作者已经取消了这台设备的授权，你无法继续查看审核任务。如果需要继续审核，请让创作者重新授权。
          </Notice>
          <Button
            onClick={() => {
              window.localStorage.removeItem(TOKEN_KEY);
              setToken(null);
              setDevice(null);
            }}
          >
            退出
          </Button>
        </Card>
      </div>
    );
  }

  const versionMatch = route.match(/^\/versions\/([^/]+)$/);

  return (
    <div className="page" style={{ maxWidth: 720, paddingBottom: 96 }}>
      <div className="row-between">
        <div className="row" style={{ gap: 12 }}>
          <span className="chip">
            <Smartphone size={18} />
          </span>
          <div>
            <div style={{ fontWeight: 600 }}>{device.name}</div>
            <div className="small muted">审核设备</div>
          </div>
        </div>
        <Button
          variant="ghost"
          size="small"
          onClick={() => {
            window.localStorage.removeItem(TOKEN_KEY);
            setToken(null);
            setDevice(null);
          }}
        >
          <LogOut size={16} />
          退出
        </Button>
      </div>

      {connectionError ? (
        <Notice tone="amber">
          与创作者电脑的连接暂时中断，正在自动重试…（{connectionError}）
        </Notice>
      ) : null}

      {versionMatch ? (
        <VersionView api={api!} versionId={versionMatch[1]} device={device} />
      ) : (
        <TasksView api={api!} />
      )}
    </div>
  );
}

function JoinScreen({ onJoined }: { onJoined: (token: string) => void }) {
  const [code, setCode] = useState('');
  const [name, setName] = useState('');
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  async function join() {
    setBusy(true);
    setError(null);
    try {
      const client = new ApiClient(window.location.origin, null);
      const result = await client.post<{ token: string }>('/api/review/join', {
        code: code.trim(),
        device_name: name.trim() || '我的设备',
        platform: detectPlatform(),
      });
      onJoined(result.token);
    } catch (err) {
      setError(errorMessage(err));
    } finally {
      setBusy(false);
    }
  }

  return (
    <div className="page" style={{ maxWidth: 480, paddingTop: 64 }}>
      <Card className="stack">
        <div className="row" style={{ gap: 12 }}>
          <span className="chip chip-lg">
            <ClipboardCheck size={26} />
          </span>
          <div>
            <h1>加入审核</h1>
            <p className="muted">填写创作者页面上显示的配对码。</p>
          </div>
        </div>
        {error ? <Notice tone="error">{error}</Notice> : null}
        <label className="field">
          <span className="label">配对码</span>
          <input
            className="input"
            inputMode="numeric"
            placeholder="6 位数字"
            value={code}
            onChange={(event) => setCode(event.target.value)}
            style={{ fontSize: 24, letterSpacing: '0.2em', textAlign: 'center' }}
          />
        </label>
        <label className="field">
          <span className="label">这台设备的名字</span>
          <input
            className="input"
            placeholder="例如：我的手机"
            value={name}
            onChange={(event) => setName(event.target.value)}
          />
        </label>
        <Button onClick={join} loading={busy} disabled={code.trim().length < 4} block>
          加入审核
        </Button>
      </Card>
    </div>
  );
}

function WaitingScreen({ device, onLeave }: { device: Device; onLeave: () => void }) {
  return (
    <div className="page" style={{ maxWidth: 480, paddingTop: 64 }}>
      <Card className="stack">
        <div className="row" style={{ gap: 12 }}>
          <span className="chip chip-lg chip-amber">
            <ShieldAlert size={26} />
          </span>
          <div>
            <h1>等待创作者授权</h1>
            <p className="muted">设备「{device.name}」已经加入。</p>
          </div>
        </div>
        <Notice tone="amber">
          请让创作者在电脑上的“设备”页面点击“授权为审核设备”。授权后这个页面会自动进入审核任务。
        </Notice>
        <div className="row">
          <span className="spinner" aria-hidden />
          <span className="muted">正在等待授权…</span>
        </div>
        <Button variant="ghost" onClick={onLeave}>
          取消并退出
        </Button>
      </Card>
    </div>
  );
}
