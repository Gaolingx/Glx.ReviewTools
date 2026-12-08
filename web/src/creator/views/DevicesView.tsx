import { useCallback, useEffect, useState } from 'react';
import QRCode from 'qrcode';
import {
  Check,
  Laptop,
  RefreshCw,
  Search,
  ShieldCheck,
  ShieldOff,
  Smartphone,
  Wifi,
} from 'lucide-react';
import { errorMessage } from '../../shared/api';
import { Button, Card, Empty, Field, IconChip, Loading, Notice, PageHeader, Pill } from '../../shared/components';
import { formatTime, platformLabel } from '../../shared/format';
import type { Device, DiscoveredReceiver, ServerStatus } from '../../shared/types';
import { useApp } from '../App';

export function DevicesView() {
  const { api, status, devices, refreshDevices, notify } = useApp();
  const [qr, setQr] = useState<string | null>(null);
  const [scanning, setScanning] = useState(false);
  const [found, setFound] = useState<DiscoveredReceiver[]>([]);
  const [connecting, setConnecting] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [manualOpen, setManualOpen] = useState(false);
  const [manualHost, setManualHost] = useState('');
  const [manualPort, setManualPort] = useState('8788');
  const [busyId, setBusyId] = useState<string | null>(null);

  const pairing = status?.pairing ?? null;
  const reviewUrl = status?.review_url ?? null;

  useEffect(() => {
    if (!reviewUrl) return;
    QRCode.toDataURL(reviewUrl, { margin: 1, width: 220 })
      .then(setQr)
      .catch(() => setQr(null));
  }, [reviewUrl]);

  const scan = useCallback(async () => {
    setScanning(true);
    setError(null);
    try {
      const result = await api.get<DiscoveredReceiver[]>('/api/devices/discover');
      setFound(result);
      if (result.length === 0) {
        setError(
          '没有找到接收电脑。请确认接收电脑上的程序已经启动，并且两台设备连接的是同一个局域网。',
        );
      }
    } catch (err) {
      setError(errorMessage(err));
    } finally {
      setScanning(false);
    }
  }, [api]);

  useEffect(() => {
    scan();
  }, [scan]);

  async function connect(host: string, port: number) {
    setConnecting(`${host}:${port}`);
    setError(null);
    try {
      const device = await api.post<Device>('/api/devices/receivers/connect', { host, port });
      await refreshDevices();
      notify(`已连接接收电脑「${device.name}」`, 'mint');
      setManualOpen(false);
    } catch (err) {
      setError(errorMessage(err));
    } finally {
      setConnecting(null);
    }
  }

  async function authorize(device: Device) {
    setBusyId(device.id);
    try {
      await api.post(`/api/devices/${device.id}/authorize`);
      await refreshDevices();
      notify(`已授权「${device.name}」`, 'mint');
    } catch (err) {
      notify(errorMessage(err), 'error');
    } finally {
      setBusyId(null);
    }
  }

  async function revoke(device: Device) {
    setBusyId(device.id);
    try {
      await api.post(`/api/devices/${device.id}/revoke`);
      await refreshDevices();
      notify(`已取消「${device.name}」的授权`, 'mint');
    } catch (err) {
      notify(errorMessage(err), 'error');
    } finally {
      setBusyId(null);
    }
  }

  async function toggleDownload(device: Device) {
    setBusyId(device.id);
    try {
      await api.patch(`/api/devices/${device.id}`, { can_download: !device.can_download });
      await refreshDevices();
    } catch (err) {
      notify(errorMessage(err), 'error');
    } finally {
      setBusyId(null);
    }
  }

  async function rename(device: Device, name: string) {
    if (!name.trim() || name === device.name) return;
    setBusyId(device.id);
    try {
      await api.patch(`/api/devices/${device.id}`, { name: name.trim() });
      await refreshDevices();
    } catch (err) {
      notify(errorMessage(err), 'error');
    } finally {
      setBusyId(null);
    }
  }

  async function ping(device: Device) {
    setBusyId(device.id);
    try {
      const info = await api.post<{ free_bytes?: number; receive_root?: string }>(
        `/api/devices/${device.id}/ping`,
      );
      await refreshDevices();
      notify(
        `连接正常，接收电脑可用空间 ${info.free_bytes ? `${(info.free_bytes / 1024 ** 3).toFixed(1)} GB` : '未知'}`,
        'mint',
      );
    } catch (err) {
      notify(errorMessage(err), 'error');
    } finally {
      setBusyId(null);
    }
  }

  const reviewers = devices.filter((d) => d.kind === 'reviewer');
  const pending = reviewers.filter((d) => d.status === 'pending');
  const authorized = reviewers.filter((d) => d.status === 'authorized');
  const revoked = reviewers.filter((d) => d.status === 'revoked');
  const receivers = devices.filter((d) => d.kind === 'receiver');

  return (
    <>
      <PageHeader
        title="设备"
        description="手机和笔记本通过浏览器加入审核；接收电脑需要先运行接收程序，再在这里连接。"
        actions={
          <Button variant="ghost" size="small" onClick={refreshDevices}>
            <RefreshCw size={16} />
            刷新状态
          </Button>
        }
      />

      {error ? <Notice tone="error">{error}</Notice> : null}

      <Card className="stack">
        <div className="card-header" style={{ marginBottom: 0 }}>
          <IconChip size="lg">
            <Smartphone size={26} />
          </IconChip>
          <div>
            <div className="card-title">连接审核设备（手机 / 笔记本浏览器）</div>
            <div className="card-desc">按下面四步操作，不需要修改任何设置。</div>
          </div>
        </div>

        <div className="split">
          <div className="stack">
            <div className="stack" style={{ gap: 12 }}>
              <div className="step current">1. 确认手机和这台电脑连接同一个 Wi-Fi</div>
              <div className="step current">
                2. 用手机浏览器扫描右侧二维码，或手动打开下面的地址
              </div>
              <div className="step current">3. 在页面上填写配对码并输入设备名称</div>
              <div className="step current">4. 回到这里，在“待授权”列表中点击授权</div>
            </div>
            <div className="stack" style={{ gap: 8 }}>
              <div className="label">审核页面地址</div>
              {status?.lan_urls.map((url) => (
                <div key={url} className="mono">
                  {url}/review
                </div>
              ))}
              {status && status.lan_urls.length === 0 ? (
                <Notice tone="amber">
                  没有检测到局域网地址。请确认这台电脑已经连接到路由器或 Wi-Fi。
                </Notice>
              ) : null}
            </div>
            {pairing ? (
              <div className="stack" style={{ gap: 8 }}>
                <div className="label">配对码</div>
                <div className="code-badge" data-testid="pairing-code">
                  {pairing.code}
                </div>
                <div className="row">
                  <Button
                    variant="secondary"
                    size="small"
                    onClick={async () => {
                      await api.post('/api/devices/pairing-code');
                      const next = await api.get<ServerStatus>('/api/admin/status');
                      notify(`新的配对码：${next.pairing?.code ?? ''}`, 'mint');
                      await refreshDevices();
                      window.location.reload();
                    }}
                  >
                    换一个配对码
                  </Button>
                </div>
              </div>
            ) : null}
          </div>

          <div className="stack" style={{ alignItems: 'center', justifyContent: 'center' }}>
            {qr ? (
              <div className="qr-box">
                <img src={qr} alt="审核页面二维码" width={220} height={220} />
              </div>
            ) : (
              <Loading label="正在生成二维码…" />
            )}
            <span className="small muted">扫码后填写左侧的配对码</span>
          </div>
        </div>
      </Card>

      <Card className="stack" compact>
        <h3>待授权（{pending.length}）</h3>
        {pending.length === 0 ? (
          <Empty
            title="还没有设备等待授权"
            description="设备填写配对码后会出现在这里，由你决定是否授权。"
          />
        ) : (
          <div className="list">
            {pending.map((device) => (
              <div key={device.id} className="list-item">
                <span className="chip">
                  <Smartphone size={18} />
                </span>
                <div style={{ flex: 1 }}>
                  <div style={{ fontWeight: 500 }}>{device.name}</div>
                  <div className="small muted">
                    {platformLabel(device.platform)} · 请求于 {formatTime(device.created_at)}
                  </div>
                </div>
                <Button size="small" onClick={() => authorize(device)} loading={busyId === device.id}>
                  <ShieldCheck size={16} />
                  授权为审核设备
                </Button>
                <Button
                  variant="danger"
                  size="small"
                  onClick={() => revoke(device)}
                  loading={busyId === device.id}
                >
                  拒绝
                </Button>
              </div>
            ))}
          </div>
        )}
      </Card>

      <Card className="stack" compact>
        <h3>已授权的审核设备（{authorized.length}）</h3>
        {authorized.length === 0 ? (
          <Empty title="还没有授权任何审核设备" />
        ) : (
          <div className="list">
            {authorized.map((device) => (
              <DeviceRow
                key={device.id}
                device={device}
                busy={busyId === device.id}
                onRevoke={() => revoke(device)}
                onToggleDownload={() => toggleDownload(device)}
                onRename={(name) => rename(device, name)}
              />
            ))}
          </div>
        )}
        {revoked.length > 0 ? (
          <details>
            <summary className="muted small" style={{ cursor: 'pointer' }}>
              已取消授权的设备（{revoked.length}）
            </summary>
            <div className="list" style={{ marginTop: 12 }}>
              {revoked.map((device) => (
                <div key={device.id} className="list-item">
                  <div style={{ flex: 1 }}>
                    <div>{device.name}</div>
                    <div className="small muted">已取消授权，无法查看任何审核任务</div>
                  </div>
                  <Button size="small" variant="secondary" onClick={() => authorize(device)}>
                    重新授权
                  </Button>
                </div>
              ))}
            </div>
          </details>
        ) : null}
      </Card>

      <Card className="stack">
        <div className="card-header" style={{ marginBottom: 0 }}>
          <IconChip size="lg" tone="mint">
            <Laptop size={26} />
          </IconChip>
          <div>
            <div className="card-title">连接接收电脑（笔记本）</div>
            <div className="card-desc">
              在笔记本上启动接收程序后点击“查找接收电脑”，然后在笔记本上确认允许连接。
            </div>
          </div>
        </div>

        <div className="row">
          <Button variant="secondary" onClick={scan} loading={scanning}>
            <Search size={18} />
            查找接收电脑
          </Button>
          <Button variant="ghost" onClick={() => setManualOpen((open) => !open)}>
            {manualOpen ? '收起手动输入' : '手动输入地址'}
          </Button>
        </div>

        {manualOpen ? (
          <div className="row" style={{ alignItems: 'flex-end' }}>
            <Field label="接收电脑地址">
              <input
                className="input"
                placeholder="例如 192.168.1.20"
                value={manualHost}
                onChange={(event) => setManualHost(event.target.value)}
              />
            </Field>
            <Field label="端口">
              <input
                className="input"
                value={manualPort}
                onChange={(event) => setManualPort(event.target.value)}
              />
            </Field>
            <Button
              onClick={() => connect(manualHost.trim(), Number(manualPort) || 8788)}
              loading={connecting !== null}
              disabled={!manualHost.trim()}
            >
              请求连接
            </Button>
          </div>
        ) : null}

        {scanning ? <Loading label="正在局域网中查找…" /> : null}

        {found.length > 0 ? (
          <div className="list">
            {found.map((receiver) => (
              <div key={`${receiver.host}:${receiver.port}`} className="list-item">
                <span className="chip chip-mint">
                  <Wifi size={18} />
                </span>
                <div style={{ flex: 1 }}>
                  <div style={{ fontWeight: 500 }}>{receiver.name}</div>
                  <div className="small muted">
                    {receiver.host}:{receiver.port}
                  </div>
                </div>
                <Button
                  size="small"
                  onClick={() => connect(receiver.host, receiver.port)}
                  loading={connecting === `${receiver.host}:${receiver.port}`}
                >
                  <Check size={16} />
                  请求连接
                </Button>
              </div>
            ))}
          </div>
        ) : null}

        <hr className="divider" />
        <h3>已连接的接收电脑（{receivers.length}）</h3>
        {receivers.length === 0 ? (
          <Empty
            title="还没有连接接收电脑"
            description="正式交付时需要选择一台接收电脑。"
          />
        ) : (
          <div className="list">
            {receivers.map((device) => (
              <div key={device.id} className="list-item" style={{ alignItems: 'flex-start' }}>
                <span className="chip chip-mint">
                  <Laptop size={18} />
                </span>
                <div className="stack" style={{ flex: 1, gap: 4 }}>
                  <div className="row" style={{ gap: 8 }}>
                    <strong>{device.name}</strong>
                    <Pill status={device.online ? 'authorized' : 'pending'}>
                      {device.online ? '在线' : '离线'}
                    </Pill>
                  </div>
                  <div className="small muted">
                    {device.host}:{device.port} · 保存位置：{device.receive_root ?? '未知'}
                  </div>
                </div>
                <div className="row" style={{ gap: 8 }}>
                  <Button variant="secondary" size="small" onClick={() => ping(device)} loading={busyId === device.id}>
                    测试连接
                  </Button>
                  <Button variant="danger" size="small" onClick={() => revoke(device)} loading={busyId === device.id}>
                    <ShieldOff size={16} />
                    取消授权
                  </Button>
                </div>
              </div>
            ))}
          </div>
        )}
      </Card>
    </>
  );
}

function DeviceRow({
  device,
  busy,
  onRevoke,
  onToggleDownload,
  onRename,
}: {
  device: Device;
  busy: boolean;
  onRevoke: () => void;
  onToggleDownload: () => void;
  onRename: (name: string) => void;
}) {
  const [name, setName] = useState(device.name);
  useEffect(() => setName(device.name), [device.name]);
  return (
    <div className="list-item" style={{ alignItems: 'flex-start' }}>
      <span className="chip">
        <Smartphone size={18} />
      </span>
      <div className="stack" style={{ flex: 1, gap: 8 }}>
        <div className="row" style={{ gap: 8 }}>
          <input
            className="input"
            style={{ maxWidth: 220, padding: '8px 14px', fontSize: 14 }}
            value={name}
            onChange={(event) => setName(event.target.value)}
            onBlur={() => onRename(name)}
          />
          <Pill status={device.online ? 'authorized' : 'pending'}>
            {device.online ? '在线' : '离线'}
          </Pill>
        </div>
        <div className="small muted">
          {platformLabel(device.platform)} · 已分配 {device.assigned_version_count} 个版本 · 最近活动{' '}
          {formatTime(device.last_seen_at)}
        </div>
      </div>
      <div className="row" style={{ gap: 8 }}>
        <Button variant="secondary" size="small" onClick={onToggleDownload} loading={busy}>
          {device.can_download ? '关闭下载权限' : '开启下载权限'}
        </Button>
        <Button variant="danger" size="small" onClick={onRevoke} loading={busy}>
          <ShieldOff size={16} />
          取消授权
        </Button>
      </div>
    </div>
  );
}
