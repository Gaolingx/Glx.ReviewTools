import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import {
  ArrowLeft,
  CheckCircle2,
  Clock,
  FilePlus2,
  FolderPlus,
  MessageSquare,
  RefreshCw,
  Send,
  ShieldAlert,
  Truck,
} from 'lucide-react';
import { errorMessage } from '../../shared/api';
import { isDesktop, pickFiles, pickFolder } from '../../shared/bridge';
import {
  Button,
  Card,
  Empty,
  Field,
  IconChip,
  Loading,
  Notice,
  Pill,
  Progress,
} from '../../shared/components';
import { FilePreview } from '../../shared/FilePreview';
import {
  formatTime,
  formatTimecode,
  humanBytes,
  kindLabel,
  platformLabel,
  statusLabel,
} from '../../shared/format';
import type {
  Delivery,
  Device,
  Project,
  VersionDetail,
  VersionItemInput,
  VersionPlan,
  VersionSummary,
} from '../../shared/types';
import { useApp } from '../App';
import { FolderPicker } from '../components/FolderPicker';

export function ProjectDetail({ projectId, tab }: { projectId: string; tab: string }) {
  const { api } = useApp();
  const [project, setProject] = useState<Project | null>(null);
  const [versions, setVersions] = useState<VersionSummary[]>([]);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);

  const refresh = useCallback(async () => {
    try {
      const [nextProject, nextVersions] = await Promise.all([
        api.get<Project>(`/api/projects/${projectId}`),
        api.get<VersionSummary[]>(`/api/projects/${projectId}/versions`),
      ]);
      setProject(nextProject);
      setVersions(nextVersions);
      setError(null);
    } catch (err) {
      setError(errorMessage(err));
    } finally {
      setLoading(false);
    }
  }, [api, projectId]);

  useEffect(() => {
    refresh();
    const onChange = () => refresh();
    window.addEventListener('glx:version-changed', onChange);
    return () => window.removeEventListener('glx:version-changed', onChange);
  }, [refresh]);

  if (loading) return <Loading />;
  if (error) return <Notice tone="error">{error}</Notice>;
  if (!project) return null;

  const latest = versions[0] ?? null;
  const approved = versions.find((v) => v.status === 'approved');

  const steps = [
    { label: '选择待审内容', done: versions.length > 0 },
    { label: '提交审核', done: versions.length > 0 },
    {
      label: '查看反馈',
      done: versions.some((v) => v.comment_count > 0 || v.status !== 'submitted'),
      current: versions.length > 0 && !approved,
    },
    { label: '审核通过', done: Boolean(approved), current: Boolean(latest && latest.status !== 'approved') },
    { label: '正式交付', done: versions.some((v) => v.delivered) },
  ];

  return (
    <>
      <div className="row-between">
        <div className="row">
          <Button variant="ghost" size="small" onClick={() => (window.location.hash = '/projects')}>
            <ArrowLeft size={16} />
            返回项目列表
          </Button>
        </div>
        <Button variant="ghost" size="small" onClick={refresh}>
          <RefreshCw size={16} />
          刷新
        </Button>
      </div>

      <Card className="stack" compact>
        <div className="row-between">
          <div className="stack" style={{ gap: 4 }}>
            <h1>{project.name}</h1>
            <div className="muted">
              {[project.project_date, project.brand].filter(Boolean).join(' · ')}
            </div>
            <div className="mono small muted">{project.folder_path}</div>
          </div>
          <div className="stack" style={{ alignItems: 'flex-end', gap: 8 }}>
            {latest ? (
              <Pill status={latest.status}>
                最新 {latest.label} · {statusLabel(latest.status)}
              </Pill>
            ) : (
              <span className="pill">还没有提交审核</span>
            )}
          </div>
        </div>
        <div className="stepper">
          {steps.map((step) => (
            <span
              key={step.label}
              className={`step ${step.done ? 'done' : step.current ? 'current' : ''}`}
            >
              {step.done ? <CheckCircle2 size={16} /> : <Clock size={16} />}
              {step.label}
            </span>
          ))}
        </div>
      </Card>

      <div className="tabs">
        <button
          className={`tab ${tab === 'submit' ? 'active' : ''}`}
          onClick={() => (window.location.hash = `/projects/${projectId}?tab=submit`)}
        >
          提交审核
        </button>
        <button
          className={`tab ${tab === 'feedback' ? 'active' : ''}`}
          onClick={() => (window.location.hash = `/projects/${projectId}?tab=feedback`)}
        >
          版本与反馈
          {versions.length > 0 ? <span className="tag" style={{ marginLeft: 8 }}>{versions.length}</span> : null}
        </button>
        <button
          className={`tab ${tab === 'deliver' ? 'active' : ''}`}
          onClick={() => (window.location.hash = `/projects/${projectId}?tab=deliver`)}
        >
          正式交付
        </button>
      </div>

      {tab === 'submit' ? (
        <SubmitTab project={project} versions={versions} onSubmitted={refresh} />
      ) : null}
      {tab === 'feedback' ? <FeedbackTab versions={versions} /> : null}
      {tab === 'deliver' ? <DeliverTab project={project} versions={versions} /> : null}
    </>
  );
}

/* ---------------- 提交审核 ---------------- */

function SubmitTab({
  project,
  versions,
  onSubmitted,
}: {
  project: Project;
  versions: VersionSummary[];
  onSubmitted: () => Promise<void>;
}) {
  const { api, devices, notify } = useApp();
  const [items, setItems] = useState<VersionItemInput[]>([]);
  const [plan, setPlan] = useState<VersionPlan | null>(null);
  const [planError, setPlanError] = useState<string | null>(null);
  const [note, setNote] = useState('');
  const [selectedDevices, setSelectedDevices] = useState<string[]>([]);
  const [busy, setBusy] = useState(false);
  const [picking, setPicking] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const reviewers = useMemo(
    () => devices.filter((d) => d.kind === 'reviewer' && d.status === 'authorized'),
    [devices],
  );

  useEffect(() => {
    if (items.length === 0) {
      setPlan(null);
      return;
    }
    let cancelled = false;
    api
      .post<VersionPlan>(`/api/projects/${project.id}/versions/preview`, { items })
      .then((result) => {
        if (!cancelled) {
          setPlan(result);
          setPlanError(null);
        }
      })
      .catch((err) => {
        if (!cancelled) {
          setPlan(null);
          setPlanError(errorMessage(err));
        }
      });
    return () => {
      cancelled = true;
    };
  }, [api, items, project.id]);

  async function addNativeFiles() {
    const paths = await pickFiles('选择要提交审核的文件');
    if (paths.length > 0) {
      setItems((current) => [
        ...current,
        ...paths.map((path) => ({ path, is_dir: false })),
      ]);
    }
  }

  async function addNativeFolder() {
    const path = await pickFolder('选择要提交审核的文件夹');
    if (path) {
      setItems((current) => [...current, { path, is_dir: true }]);
    }
  }

  async function submit() {
    setBusy(true);
    setError(null);
    try {
      const detail = await api.post<VersionDetail>(`/api/projects/${project.id}/versions`, {
        items,
        note,
        reviewer_device_ids: selectedDevices,
      });
      await onSubmitted();
      notify(`已提交 ${detail.version.label}，等待审核`, 'mint');
      setItems([]);
      setNote('');
      setPlan(null);
      window.location.hash = `/projects/${project.id}?tab=feedback`;
    } catch (err) {
      setError(errorMessage(err));
    } finally {
      setBusy(false);
    }
  }

  const nextLabel = `V${String((versions[0]?.version_no ?? 0) + 1).padStart(2, '0')}`;

  return (
    <div className="stack">
      {error ? <Notice tone="error">{error}</Notice> : null}

      <Card className="stack">
        <div className="card-header" style={{ marginBottom: 0 }}>
          <IconChip size="lg">
            <FilePlus2 size={26} />
          </IconChip>
          <div>
            <div className="card-title">1. 选择本次要审核的内容</div>
            <div className="card-desc">
              提交后会生成 {nextLabel} 的独立快照，之后继续修改工作文件也不会影响这个版本。
            </div>
          </div>
        </div>

        <div className="row">
          {isDesktop() ? (
            <>
              <Button variant="secondary" onClick={addNativeFiles}>
                <FilePlus2 size={18} />
                选择文件
              </Button>
              <Button variant="secondary" onClick={addNativeFolder}>
                <FolderPlus size={18} />
                选择文件夹
              </Button>
            </>
          ) : (
            <Button variant="secondary" onClick={() => setPicking(true)}>
              <FilePlus2 size={18} />
              选择文件或文件夹
            </Button>
          )}
          {items.length > 0 ? (
            <Button variant="ghost" onClick={() => setItems([])}>
              清空选择
            </Button>
          ) : null}
        </div>

        {items.length > 0 ? (
          <div className="list">
            {items.map((item) => (
              <div key={item.path} className="list-item">
                <div style={{ flex: 1, minWidth: 0 }}>
                  <div className="mono" style={{ wordBreak: 'break-all' }}>
                    {item.path}
                  </div>
                  <div className="small muted">{item.is_dir ? '文件夹（会包含其中所有文件）' : '文件'}</div>
                </div>
                <Button
                  variant="ghost"
                  size="small"
                  onClick={() => setItems((current) => current.filter((i) => i.path !== item.path))}
                >
                  移除
                </Button>
              </div>
            ))}
          </div>
        ) : (
          <Empty
            title="还没有选择内容"
            description="可以选择一个或多个文件，也可以直接选择整个文件夹。"
          />
        )}

        {planError ? <Notice tone="error">{planError}</Notice> : null}

        {plan ? (
          <div className="stack">
            <div className="row-between">
              <h3>本次将提交 {plan.file_count} 个文件</h3>
              <span className="tag">共 {humanBytes(plan.total_bytes)}</span>
            </div>
            <div className="list scroll-y">
              {plan.files.map((file) => (
                <div key={file.rel_path} className="list-item">
                  <span className={`chip ${file.previewable ? '' : 'chip-amber'}`}>
                    <FilePlus2 size={16} />
                  </span>
                  <div style={{ flex: 1, minWidth: 0 }}>
                    <div style={{ fontWeight: 500, wordBreak: 'break-all' }}>{file.rel_path}</div>
                    <div className="small muted">
                      {kindLabel(file.kind)} · {humanBytes(file.size)} ·{' '}
                      {file.previewable ? '审核端可直接预览' : '审核端需下载后查看'}
                    </div>
                  </div>
                </div>
              ))}
            </div>
            {plan.skipped.length > 0 ? (
              <Notice tone="amber">已跳过：{plan.skipped.join('、')}</Notice>
            ) : null}
          </div>
        ) : null}
      </Card>

      <Card className="stack">
        <div className="card-header" style={{ marginBottom: 0 }}>
          <IconChip size="lg">
            <Send size={26} />
          </IconChip>
          <div>
            <div className="card-title">2. 选择审核设备并提交</div>
            <div className="card-desc">只有已授权的审核设备才能看到这次提交的内容。</div>
          </div>
        </div>

        {reviewers.length === 0 ? (
          <Notice tone="amber">
            <div className="stack" style={{ gap: 8 }}>
              <div>还没有可用的审核设备。请先到“设备”页面连接手机或笔记本。</div>
              <div>
                <Button variant="secondary" size="small" onClick={() => (window.location.hash = '/devices')}>
                  去连接设备
                </Button>
              </div>
            </div>
          </Notice>
        ) : (
          <div className="list">
            {reviewers.map((device) => (
              <label key={device.id} className="checkbox-row">
                <input
                  type="checkbox"
                  checked={selectedDevices.includes(device.id)}
                  onChange={(event) =>
                    setSelectedDevices((current) =>
                      event.target.checked
                        ? [...current, device.id]
                        : current.filter((id) => id !== device.id),
                    )
                  }
                />
                <div style={{ flex: 1 }}>
                  <div style={{ fontWeight: 500 }}>{device.name}</div>
                  <div className="small muted">
                    {platformLabel(device.platform)} · {device.online ? '在线' : '离线'}
                  </div>
                </div>
                <Pill status={device.online ? 'authorized' : 'pending'}>
                  {device.online ? '在线' : '离线'}
                </Pill>
              </label>
            ))}
          </div>
        )}

        <Field label="本次版本说明（可选）">
          <textarea
            className="textarea"
            placeholder="例如：第一版完整文案与海报，视频为初剪。"
            value={note}
            onChange={(event) => setNote(event.target.value)}
          />
        </Field>

        <div className="row">
          <Button
            onClick={submit}
            loading={busy}
            disabled={!plan || selectedDevices.length === 0 || reviewers.length === 0}
          >
            <Send size={18} />
            提交 {nextLabel} 审核
          </Button>
          {!plan ? <span className="muted small">请先选择要审核的内容</span> : null}
          {plan && selectedDevices.length === 0 ? (
            <span className="muted small">请至少勾选一台审核设备</span>
          ) : null}
        </div>
      </Card>

      {picking ? (
        <FolderPicker
          title="选择要提交审核的内容"
          description="可以勾选多个文件或文件夹。"
          mode="items"
          onClose={() => setPicking(false)}
          onSelectItems={(chosen) => {
            setItems((current) => [...current, ...chosen]);
            setPicking(false);
          }}
        />
      ) : null}
    </div>
  );
}

/* ---------------- 版本与反馈 ---------------- */

function FeedbackTab({ versions }: { versions: VersionSummary[] }) {
  const { api, notify } = useApp();
  const [selectedVersionId, setSelectedVersionId] = useState<string | null>(
    versions[0]?.id ?? null,
  );
  const [detail, setDetail] = useState<VersionDetail | null>(null);
  const [selectedFileId, setSelectedFileId] = useState<string | null>(null);
  const [loading, setLoading] = useState(false);
  const [reply, setReply] = useState('');
  const [busy, setBusy] = useState(false);
  const videoRef = useRef<HTMLVideoElement | null>(null);

  useEffect(() => {
    if (!selectedVersionId && versions.length > 0) setSelectedVersionId(versions[0].id);
  }, [versions, selectedVersionId]);

  const load = useCallback(async () => {
    if (!selectedVersionId) return;
    setLoading(true);
    try {
      const next = await api.get<VersionDetail>(`/api/versions/${selectedVersionId}`);
      setDetail(next);
      setSelectedFileId((current) =>
        current && next.files.some((f) => f.id === current) ? current : (next.files[0]?.id ?? null),
      );
    } catch (err) {
      notify(errorMessage(err), 'error');
    } finally {
      setLoading(false);
    }
  }, [api, selectedVersionId, notify]);

  useEffect(() => {
    load();
    const onChange = () => load();
    window.addEventListener('glx:version-changed', onChange);
    return () => window.removeEventListener('glx:version-changed', onChange);
  }, [load]);

  if (versions.length === 0) {
    return (
      <Card>
        <Empty
          icon={<MessageSquare size={26} />}
          title="还没有提交过审核"
          description="在“提交审核”页面选择内容并提交后，这里会显示每个版本的反馈。"
        />
      </Card>
    );
  }

  const selectedFile = detail?.files.find((f) => f.id === selectedFileId) ?? null;
  const fileComments = (detail?.comments ?? []).filter((c) => c.file_id === selectedFileId);

  async function sendReply() {
    if (!selectedFile || !reply.trim()) return;
    setBusy(true);
    try {
      await api.post(`/api/files/${selectedFile.id}/comments`, { body: reply.trim() });
      setReply('');
      await load();
      notify('回复已发送', 'mint');
    } catch (err) {
      notify(errorMessage(err), 'error');
    } finally {
      setBusy(false);
    }
  }

  return (
    <div className="stack">
      <Card className="stack" compact>
        <div className="row-between">
          <h3>版本</h3>
          <span className="muted small">最新版本排在最前，历史版本不会被覆盖</span>
        </div>
        <div className="row" style={{ gap: 8 }}>
          {versions.map((version, index) => (
            <Button
              key={version.id}
              variant={version.id === selectedVersionId ? 'primary' : 'secondary'}
              size="small"
              onClick={() => setSelectedVersionId(version.id)}
            >
              {version.label}
              {index === 0 ? '（最新）' : '（历史）'}
              <Pill status={version.status} />
            </Button>
          ))}
        </div>
        {detail ? (
          <>
            <hr className="divider" />
            <div className="row-between">
              <div className="stack" style={{ gap: 4 }}>
                <div className="row" style={{ gap: 8 }}>
                  <strong>{detail.version.label}</strong>
                  <Pill status={detail.version.status} />
                  {detail.version.delivered ? <span className="tag">已正式交付</span> : null}
                </div>
                <div className="small muted">
                  提交于 {formatTime(detail.version.created_at)} · {detail.version.file_count} 个文件 ·{' '}
                  {humanBytes(detail.version.total_bytes)}
                </div>
                {detail.version.note ? <div>说明：{detail.version.note}</div> : null}
              </div>
              <div className="stack" style={{ gap: 4, alignItems: 'flex-end' }}>
                <div className="small muted">审核设备</div>
                <div className="row" style={{ gap: 8 }}>
                  {detail.version.assigned_devices.map((device) => (
                    <span key={device.device_id} className="tag">
                      {device.device_name}
                    </span>
                  ))}
                </div>
              </div>
            </div>
          </>
        ) : null}
      </Card>

      {loading && !detail ? <Loading /> : null}

      {detail ? (
        <div className="split">
          <Card className="stack" compact>
            <h3>文件与审核状态</h3>
            <div className="list">
              {detail.files.map((file) => (
                <div
                  key={file.id}
                  className={`list-item clickable ${file.id === selectedFileId ? 'selected' : ''}`}
                  onClick={() => setSelectedFileId(file.id)}
                >
                  <div style={{ flex: 1, minWidth: 0 }}>
                    <div style={{ fontWeight: 500, wordBreak: 'break-all' }}>{file.rel_path}</div>
                    <div className="small muted">
                      {kindLabel(file.kind)} · {humanBytes(file.size)}
                    </div>
                  </div>
                  <Pill status={file.review_status} />
                </div>
              ))}
            </div>
            <div className="stack" style={{ gap: 6 }}>
              <div className="label">审核决定明细</div>
              {detail.files.flatMap((file) =>
                file.decisions.map((decision) => (
                  <div key={`${file.id}-${decision.device_id}`} className="small">
                    {decision.device_name} · {file.name} ·{' '}
                    <strong>{statusLabel(decision.decision)}</strong>（{formatTime(decision.updated_at)}）
                  </div>
                )),
              )}
              {detail.files.every((f) => f.decisions.length === 0) ? (
                <div className="muted small">还没有收到审核决定。</div>
              ) : null}
            </div>
          </Card>

          <Card className="stack" compact>
            {selectedFile ? (
              <>
                <div className="row-between">
                  <h3>{selectedFile.name}</h3>
                  <Pill status={selectedFile.review_status} />
                </div>
                <FilePreview
                  file={selectedFile}
                  url={api.fileUrl(selectedFile.id)}
                  downloadUrl={api.fileUrl(selectedFile.id, true)}
                  canDownload
                  videoRef={videoRef}
                />
                <hr className="divider" />
                <h3>评论（{fileComments.length}）</h3>
                {fileComments.length === 0 ? (
                  <p className="muted">这个文件还没有评论。</p>
                ) : (
                  <div className="list">
                    {fileComments.map((comment) => (
                      <div key={comment.id} className="list-item" style={{ alignItems: 'flex-start' }}>
                        <div style={{ flex: 1 }}>
                          <div className="row" style={{ gap: 8 }}>
                            <strong>{comment.author_name}</strong>
                            <span className="small muted">{formatTime(comment.created_at)}</span>
                            {comment.timecode_ms !== null ? (
                              <button
                                className="tag"
                                style={{ cursor: 'pointer', border: 'none' }}
                                onClick={() => {
                                  if (videoRef.current) {
                                    videoRef.current.currentTime = (comment.timecode_ms ?? 0) / 1000;
                                    videoRef.current.play().catch(() => undefined);
                                  }
                                }}
                              >
                                跳到 {formatTimecode(comment.timecode_ms)}
                              </button>
                            ) : null}
                          </div>
                          <div>{comment.body}</div>
                        </div>
                      </div>
                    ))}
                  </div>
                )}
                <div className="row">
                  <input
                    className="input"
                    placeholder="回复审核者…"
                    value={reply}
                    onChange={(event) => setReply(event.target.value)}
                    onKeyDown={(event) => {
                      if (event.key === 'Enter') sendReply();
                    }}
                  />
                  <Button size="small" onClick={sendReply} loading={busy} disabled={!reply.trim()}>
                    发送
                  </Button>
                </div>
              </>
            ) : (
              <Empty title="选择一个文件查看预览与评论" />
            )}
          </Card>
        </div>
      ) : null}
    </div>
  );
}

/* ---------------- 正式交付 ---------------- */

function DeliverTab({ project, versions }: { project: Project; versions: VersionSummary[] }) {
  const { api, devices, notify } = useApp();
  const [deliveries, setDeliveries] = useState<Delivery[]>([]);
  const [selectedVersionId, setSelectedVersionId] = useState<string | null>(null);
  const [selectedDeviceId, setSelectedDeviceId] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const approvedVersions = versions.filter((v) => v.status === 'approved');
  const receivers = devices.filter((d) => d.kind === 'receiver' && d.status === 'authorized');

  const loadDeliveries = useCallback(async () => {
    try {
      const all = await api.get<Delivery[]>('/api/deliveries');
      setDeliveries(all.filter((d) => d.project_id === project.id));
    } catch (err) {
      setError(errorMessage(err));
    }
  }, [api, project.id]);

  useEffect(() => {
    loadDeliveries();
    const onChange = () => loadDeliveries();
    window.addEventListener('glx:delivery-changed', onChange);
    return () => window.removeEventListener('glx:delivery-changed', onChange);
  }, [loadDeliveries]);

  useEffect(() => {
    if (!selectedVersionId && approvedVersions.length > 0) {
      setSelectedVersionId(approvedVersions[0].id);
    }
  }, [approvedVersions, selectedVersionId]);

  useEffect(() => {
    if (!selectedDeviceId && receivers.length > 0) {
      setSelectedDeviceId(receivers[0].id);
    }
  }, [receivers, selectedDeviceId]);

  async function deliver() {
    if (!selectedVersionId || !selectedDeviceId) return;
    setBusy(true);
    setError(null);
    try {
      await api.post<Delivery>('/api/deliveries', {
        version_id: selectedVersionId,
        device_id: selectedDeviceId,
      });
      await loadDeliveries();
      notify('已开始正式交付', 'mint');
    } catch (err) {
      setError(errorMessage(err));
    } finally {
      setBusy(false);
    }
  }

  async function retry(deliveryId: string) {
    setBusy(true);
    try {
      await api.post(`/api/deliveries/${deliveryId}/retry`);
      await loadDeliveries();
      notify('已继续传输', 'mint');
    } catch (err) {
      notify(errorMessage(err), 'error');
    } finally {
      setBusy(false);
    }
  }

  return (
    <div className="stack">
      {error ? <Notice tone="error">{error}</Notice> : null}

      <Card className="stack">
        <div className="card-header" style={{ marginBottom: 0 }}>
          <IconChip size="lg">
            <Truck size={26} />
          </IconChip>
          <div>
            <div className="card-title">正式交付</div>
            <div className="card-desc">
              只有审核通过的具体版本可以交付。系统会传输被批准的那份快照，而不是当前工作文件。
            </div>
          </div>
        </div>

        {approvedVersions.length === 0 ? (
          <Notice tone="amber">
            <ShieldAlert size={18} style={{ flex: 'none', marginTop: 2 }} />
            <div>
              还没有审核通过的版本。最新版本状态为
              {versions[0] ? `「${statusLabel(versions[0].status)}」` : '「未提交」'}
              ，需要全部文件审核通过后才能交付。
            </div>
          </Notice>
        ) : (
          <>
            <div className="stack" style={{ gap: 8 }}>
              <div className="label">选择要交付的版本</div>
              <div className="row" style={{ gap: 8 }}>
                {approvedVersions.map((version) => (
                  <Button
                    key={version.id}
                    variant={version.id === selectedVersionId ? 'primary' : 'secondary'}
                    size="small"
                    onClick={() => setSelectedVersionId(version.id)}
                  >
                    {version.label}
                    {version.delivered ? '（已交付过）' : ''}
                  </Button>
                ))}
              </div>
            </div>

            <div className="stack" style={{ gap: 8 }}>
              <div className="label">选择接收电脑</div>
              {receivers.length === 0 ? (
                <Notice tone="amber">
                  <div className="stack" style={{ gap: 8 }}>
                    <div>还没有连接接收电脑。</div>
                    <div>
                      <Button
                        variant="secondary"
                        size="small"
                        onClick={() => (window.location.hash = '/devices')}
                      >
                        去连接接收电脑
                      </Button>
                    </div>
                  </div>
                </Notice>
              ) : (
                <div className="list">
                  {receivers.map((device) => (
                    <label key={device.id} className="checkbox-row">
                      <input
                        type="radio"
                        name="receiver"
                        checked={device.id === selectedDeviceId}
                        onChange={() => setSelectedDeviceId(device.id)}
                      />
                      <div style={{ flex: 1 }}>
                        <div style={{ fontWeight: 500 }}>{device.name}</div>
                        <div className="small muted">
                          {device.online ? '在线' : '离线'} · 保存位置：{device.receive_root ?? '未知'}
                        </div>
                      </div>
                      <Pill status={device.online ? 'authorized' : 'pending'}>
                        {device.online ? '在线' : '离线'}
                      </Pill>
                    </label>
                  ))}
                </div>
              )}
            </div>

            <div className="row">
              <Button
                onClick={deliver}
                loading={busy}
                disabled={!selectedVersionId || !selectedDeviceId}
              >
                <Truck size={18} />
                确认正式交付
              </Button>
            </div>
          </>
        )}
      </Card>

      <Card className="stack" compact>
        <h3>交付记录</h3>
        {deliveries.length === 0 ? (
          <Empty title="还没有交付记录" description="交付发起后，这里会显示进度、保存位置和结果。" />
        ) : (
          <div className="list">
            {deliveries.map((delivery) => (
              <div key={delivery.id} className="list-item" style={{ alignItems: 'flex-start' }}>
                <div className="stack" style={{ flex: 1, gap: 8 }}>
                  <div className="row-between">
                    <div className="row" style={{ gap: 8 }}>
                      <strong>
                        {delivery.project_name} {delivery.version_label}
                      </strong>
                      <Pill status={delivery.status} />
                    </div>
                    <span className="small muted">{formatTime(delivery.created_at)}</span>
                  </div>
                  <div className="small muted">接收电脑：{delivery.device_name}</div>
                  <Progress
                    value={delivery.transferred_bytes}
                    total={delivery.total_bytes}
                    tone={delivery.status === 'completed' ? 'mint' : undefined}
                  />
                  <div className="small muted">
                    {humanBytes(delivery.transferred_bytes)} / {humanBytes(delivery.total_bytes)}
                  </div>
                  {delivery.status === 'completed' && delivery.target_path ? (
                    <Notice tone="mint">
                      交付成功，文件保存在接收电脑的：<span className="mono">{delivery.target_path}</span>
                    </Notice>
                  ) : null}
                  {delivery.status === 'failed' ? (
                    <Notice tone="error">
                      <div className="stack" style={{ gap: 8 }}>
                        <div>交付失败：{delivery.error ?? '未知原因'}</div>
                        <div>
                          <Button size="small" onClick={() => retry(delivery.id)} loading={busy}>
                            继续传输
                          </Button>
                        </div>
                      </div>
                    </Notice>
                  ) : null}
                </div>
              </div>
            ))}
          </div>
        )}
      </Card>
    </div>
  );
}

export type { Device };
