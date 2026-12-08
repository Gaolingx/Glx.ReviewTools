import { useCallback, useEffect, useState } from 'react';
import { Check, FolderOpen, HardDrive, Laptop, ShieldOff, Wifi, X } from 'lucide-react';
import { ApiClient, errorMessage } from '../shared/api';
import { desktopServerInfo, isDesktop, openPath, pickFolder } from '../shared/bridge';
import { Button, Card, Empty, Field, IconChip, Loading, Notice, PageHeader, Pill, Progress } from '../shared/components';
import { formatTime, humanBytes } from '../shared/format';
import type { ReceiverSnapshot } from '../shared/types';

export default function App() {
  const [api, setApi] = useState<ApiClient | null>(null);
  const [snapshot, setSnapshot] = useState<ReceiverSnapshot | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [name, setName] = useState('');

  useEffect(() => {
    let cancelled = false;
    desktopServerInfo()
      .then((info) => {
        if (cancelled) return;
        if (info) {
          setApi(new ApiClient(info.baseUrl, info.token));
          return;
        }
        // 浏览器里直接打开时，可以通过地址参数连接本机接收服务（调试与自动化测试用）。
        const params = new URLSearchParams(window.location.search);
        const token = params.get('token');
        if (token) {
          setApi(new ApiClient(params.get('base') ?? window.location.origin, token));
          return;
        }
        setError('这个页面需要在接收端程序中打开。');
      })
      .catch((err) => setError(errorMessage(err)));
    return () => {
      cancelled = true;
    };
  }, []);

  const load = useCallback(async () => {
    if (!api) return;
    try {
      const next = await api.get<ReceiverSnapshot>('/local/status');
      setSnapshot(next);
      setName(next.name);
      setError(null);
    } catch (err) {
      setError(errorMessage(err));
    }
  }, [api]);

  useEffect(() => {
    if (!api) return;
    load();
    const unsubscribe = api.subscribe('/local/events', () => load());
    const timer = window.setInterval(load, 5000);
    return () => {
      unsubscribe();
      window.clearInterval(timer);
    };
  }, [api, load]);

  if (error && !snapshot) {
    return (
      <div className="page" style={{ maxWidth: 520 }}>
        <Card className="stack">
          <h1>接收端无法启动</h1>
          <Notice tone="error">{error}</Notice>
        </Card>
      </div>
    );
  }

  if (!api || !snapshot) {
    return (
      <div className="page">
        <Loading label="正在启动接收服务…" />
      </div>
    );
  }

  async function approve(requestId: string) {
    setBusy(true);
    try {
      await api!.post(`/local/pair-requests/${requestId}/approve`);
      await load();
    } catch (err) {
      setError(errorMessage(err));
    } finally {
      setBusy(false);
    }
  }

  async function deny(requestId: string) {
    setBusy(true);
    try {
      await api!.post(`/local/pair-requests/${requestId}/deny`);
      await load();
    } catch (err) {
      setError(errorMessage(err));
    } finally {
      setBusy(false);
    }
  }

  async function revoke(serverId: string) {
    setBusy(true);
    try {
      await api!.post(`/local/creators/${serverId}/revoke`);
      await load();
    } catch (err) {
      setError(errorMessage(err));
    } finally {
      setBusy(false);
    }
  }

  async function changeFolder() {
    const path = await pickFolder('选择接收文件的保存位置');
    if (!path) return;
    setBusy(true);
    try {
      await api!.post('/local/config', { receive_root: path });
      await load();
    } catch (err) {
      setError(errorMessage(err));
    } finally {
      setBusy(false);
    }
  }

  async function saveName() {
    if (!name.trim() || name === snapshot!.name) return;
    setBusy(true);
    try {
      await api!.post('/local/config', { name: name.trim() });
      await load();
    } catch (err) {
      setError(errorMessage(err));
    } finally {
      setBusy(false);
    }
  }

  const pending = snapshot.pair_requests.filter((r) => r.status === 'pending');

  return (
    <div className="page" style={{ maxWidth: 900 }}>
      <PageHeader
        title="接收电脑"
        description="保持这个程序开启，创作者就可以在它的电脑上找到这台电脑并正式交付文件。"
      />

      {error ? <Notice tone="error">{error}</Notice> : null}

      {pending.length > 0 ? (
        <Card className="stack">
          <h2>连接请求</h2>
          {pending.map((request) => (
            <div key={request.request_id} className="list-item">
              <span className="chip chip-amber">
                <Wifi size={18} />
              </span>
              <div style={{ flex: 1 }}>
                <div style={{ fontWeight: 600 }}>{request.creator_name} 请求连接这台电脑</div>
                <div className="small muted">
                  请求时间 {formatTime(request.created_at)} · 允许后对方可以把审核通过的文件交付到这台电脑
                </div>
              </div>
              <Button size="small" onClick={() => approve(request.request_id)} loading={busy}>
                <Check size={16} />
                允许连接
              </Button>
              <Button variant="danger" size="small" onClick={() => deny(request.request_id)} loading={busy}>
                <X size={16} />
                拒绝
              </Button>
            </div>
          ))}
        </Card>
      ) : null}

      <Card className="stack">
        <div className="card-header" style={{ marginBottom: 0 }}>
          <IconChip size="lg">
            <Laptop size={26} />
          </IconChip>
          <div>
            <div className="card-title">这台电脑</div>
            <div className="card-desc">
              {snapshot.creators.length > 0
                ? `已允许 ${snapshot.creators.length} 台创作者电脑连接`
                : '还没有创作者电脑连接'}
            </div>
          </div>
        </div>

        <div className="row" style={{ alignItems: 'flex-end' }}>
          <Field label="设备名称">
            <input
              className="input"
              value={name}
              onChange={(event) => setName(event.target.value)}
              onBlur={saveName}
            />
          </Field>
          <Button variant="secondary" onClick={changeFolder} loading={busy}>
            <FolderOpen size={18} />
            更换保存位置
          </Button>
          {isDesktop() ? (
            <Button variant="ghost" onClick={() => openPath(snapshot.receive_root)}>
              打开保存位置
            </Button>
          ) : null}
        </div>

        <div className="stack" style={{ gap: 4 }}>
          <div className="label">保存位置</div>
          <div className="mono">{snapshot.receive_root}</div>
          <div className="small muted">可用空间 {humanBytes(snapshot.free_bytes)}</div>
        </div>

        {snapshot.lan_urls && snapshot.lan_urls.length > 0 ? (
          <div className="stack" style={{ gap: 4 }}>
            <div className="label">局域网地址</div>
            {snapshot.lan_urls.map((url) => (
              <div key={url} className="mono small muted">
                {url}
              </div>
            ))}
          </div>
        ) : null}

        {snapshot.creators.length > 0 ? (
          <>
            <hr className="divider" />
            <div className="stack" style={{ gap: 8 }}>
              <div className="label">已允许连接的创作者电脑</div>
              {snapshot.creators.map((creator) => (
                <div key={creator.server_id} className="list-item">
                  <span className="chip chip-mint">
                    <HardDrive size={18} />
                  </span>
                  <div style={{ flex: 1 }}>
                    <div style={{ fontWeight: 500 }}>{creator.creator_name}</div>
                    <div className="small muted">连接于 {formatTime(creator.paired_at)}</div>
                  </div>
                  <Button
                    variant="danger"
                    size="small"
                    onClick={() => revoke(creator.server_id)}
                    loading={busy}
                  >
                    <ShieldOff size={16} />
                    断开
                  </Button>
                </div>
              ))}
            </div>
          </>
        ) : null}
      </Card>

      <Card className="stack" compact>
        <h3>交付记录</h3>
        {snapshot.deliveries.length === 0 ? (
          <Empty
            title="还没有收到交付"
            description="创作者在审核通过后发起正式交付，文件会出现在这里。"
          />
        ) : (
          <div className="list">
            {snapshot.deliveries.map((delivery) => (
              <div key={delivery.id} className="list-item" style={{ alignItems: 'flex-start' }}>
                <div className="stack" style={{ flex: 1, gap: 8 }}>
                  <div className="row-between">
                    <strong>
                      {delivery.project_name} {delivery.version_label}
                    </strong>
                    <Pill status={delivery.status} />
                  </div>
                  <div className="small muted">
                    来自 {delivery.creator_name} · {formatTime(delivery.created_at)}
                  </div>
                  <Progress
                    value={delivery.received_bytes}
                    total={delivery.total_bytes}
                    tone={delivery.status === 'completed' ? 'mint' : undefined}
                  />
                  <div className="small muted">
                    {humanBytes(delivery.received_bytes)} / {humanBytes(delivery.total_bytes)} ·{' '}
                    {delivery.files.length} 个文件
                  </div>
                  {delivery.status === 'completed' ? (
                    <Notice tone="mint">
                      已保存到：<span className="mono">{delivery.target_dir}</span>
                    </Notice>
                  ) : null}
                  {delivery.error ? <Notice tone="error">{delivery.error}</Notice> : null}
                </div>
              </div>
            ))}
          </div>
        )}
      </Card>
    </div>
  );
}
