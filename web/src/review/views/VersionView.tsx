import { useCallback, useEffect, useRef, useState } from 'react';
import { ArrowLeft, CheckCircle2, Clock, Download, MessageSquarePlus, XCircle } from 'lucide-react';
import type { ApiClient } from '../../shared/api';
import { errorMessage } from '../../shared/api';
import { Button, Card, Empty, Loading, Notice, Pill } from '../../shared/components';
import { FilePreview } from '../../shared/FilePreview';
import { formatTime, formatTimecode, humanBytes, kindLabel, statusLabel } from '../../shared/format';
import type { Device, VersionDetail, VersionFile } from '../../shared/types';

export function VersionView({
  api,
  versionId,
  device,
}: {
  api: ApiClient;
  versionId: string;
  device: Device;
}) {
  const [detail, setDetail] = useState<VersionDetail | null>(null);
  const [selectedFileId, setSelectedFileId] = useState<string | null>(null);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);
  const [comment, setComment] = useState('');
  const [timecode, setTimecode] = useState<number | null>(null);
  const [busy, setBusy] = useState(false);
  const videoRef = useRef<HTMLVideoElement | null>(null);

  const load = useCallback(async () => {
    try {
      const next = await api.get<VersionDetail>(`/api/review/versions/${versionId}`);
      setDetail(next);
      setSelectedFileId((current) =>
        current && next.files.some((f) => f.id === current) ? current : (next.files[0]?.id ?? null),
      );
      setError(null);
    } catch (err) {
      setError(errorMessage(err));
    } finally {
      setLoading(false);
    }
  }, [api, versionId]);

  useEffect(() => {
    load();
    const onChange = () => load();
    window.addEventListener('glx:review-changed', onChange);
    return () => window.removeEventListener('glx:review-changed', onChange);
  }, [load]);

  if (loading) return <Loading />;
  if (error) return <Notice tone="error">{error}</Notice>;
  if (!detail) return null;

  const file: VersionFile | null = detail.files.find((f) => f.id === selectedFileId) ?? null;
  const comments = detail.comments.filter((c) => c.file_id === selectedFileId);
  const myDecision = (target: VersionFile) =>
    target.decisions.find((d) => d.device_id === device.id)?.decision ?? null;

  async function setDecision(target: VersionFile, decision: string) {
    setBusy(true);
    try {
      await api.post(`/api/review/files/${target.id}/decision`, { decision });
      await load();
    } catch (err) {
      setError(errorMessage(err));
    } finally {
      setBusy(false);
    }
  }

  async function setAllDecision(decision: string) {
    setBusy(true);
    try {
      await api.post(`/api/review/versions/${versionId}/decision`, { decision });
      await load();
    } catch (err) {
      setError(errorMessage(err));
    } finally {
      setBusy(false);
    }
  }

  async function sendComment() {
    if (!file || !comment.trim()) return;
    setBusy(true);
    try {
      await api.post(`/api/review/files/${file.id}/comments`, {
        body: comment.trim(),
        timecode_ms: timecode,
      });
      setComment('');
      setTimecode(null);
      await load();
    } catch (err) {
      setError(errorMessage(err));
    } finally {
      setBusy(false);
    }
  }

  const latestId = detail.siblings[0]?.id;
  const isLatest = detail.version.id === latestId;

  return (
    <div className="stack">
      <div className="row-between">
        <Button variant="ghost" size="small" onClick={() => (window.location.hash = '/tasks')}>
          <ArrowLeft size={16} />
          返回任务
        </Button>
        <Pill status={detail.version.status} />
      </div>

      <Card className="stack" compact>
        <div className="row-between">
          <div className="stack" style={{ gap: 2 }}>
            <h1>{detail.project.name}</h1>
            <div className="small muted">
              {detail.version.label} · {formatTime(detail.version.created_at)}
            </div>
          </div>
          {isLatest ? <span className="tag">当前版本</span> : <span className="tag">历史版本</span>}
        </div>
        {detail.version.note ? <div>说明：{detail.version.note}</div> : null}

        {detail.siblings.length > 1 ? (
          <div className="row" style={{ gap: 8 }}>
            {detail.siblings.map((sibling) => (
              <Button
                key={sibling.id}
                size="small"
                variant={sibling.id === detail.version.id ? 'primary' : 'secondary'}
                onClick={() => (window.location.hash = `/versions/${sibling.id}`)}
              >
                {sibling.label}
                {sibling.id === latestId ? '（当前）' : '（历史）'}
              </Button>
            ))}
          </div>
        ) : null}
      </Card>

      <Card className="stack" compact>
        <h3>文件</h3>
        <div className="list">
          {detail.files.map((item) => (
            <div
              key={item.id}
              className={`list-item clickable ${item.id === selectedFileId ? 'selected' : ''}`}
              onClick={() => setSelectedFileId(item.id)}
            >
              <div style={{ flex: 1, minWidth: 0 }}>
                <div style={{ fontWeight: 500, wordBreak: 'break-all' }}>{item.rel_path}</div>
                <div className="small muted">
                  {kindLabel(item.kind)} · {humanBytes(item.size)}
                </div>
              </div>
              <Pill status={myDecision(item) ?? item.review_status} />
            </div>
          ))}
        </div>
      </Card>

      {file ? (
        <Card className="stack" compact>
          <div className="row-between">
            <h3>{file.name}</h3>
            {device.can_download ? (
              <Button
                variant="ghost"
                size="small"
                onClick={() => window.open(api.fileUrl(file.id, true), '_blank')}
              >
                <Download size={16} />
                下载
              </Button>
            ) : null}
          </div>

          <FilePreview
            file={file}
            url={api.fileUrl(file.id)}
            downloadUrl={api.fileUrl(file.id, true)}
            canDownload={device.can_download}
            videoRef={videoRef}
          />

          <div className="row" style={{ gap: 8 }}>
            <Button
              variant="mint"
              size="small"
              onClick={() => setDecision(file, 'approved')}
              loading={busy}
              disabled={myDecision(file) === 'approved'}
            >
              <CheckCircle2 size={16} />
              这个文件通过
            </Button>
            <Button
              variant="danger"
              size="small"
              onClick={() => setDecision(file, 'changes_requested')}
              loading={busy}
              disabled={myDecision(file) === 'changes_requested'}
            >
              <XCircle size={16} />
              需要修改
            </Button>
            {myDecision(file) ? (
              <span className="small muted">你的结论：{statusLabel(myDecision(file)!)}</span>
            ) : (
              <span className="small muted">你还没有给出结论</span>
            )}
          </div>

          <hr className="divider" />
          <h3>评论（{comments.length}）</h3>
          {comments.length === 0 ? (
            <p className="muted">还没有评论。</p>
          ) : (
            <div className="list">
              {comments.map((item) => (
                <div key={item.id} className="list-item" style={{ alignItems: 'flex-start' }}>
                  <div style={{ flex: 1 }}>
                    <div className="row" style={{ gap: 8 }}>
                      <strong>{item.author_name}</strong>
                      <span className="small muted">{formatTime(item.created_at)}</span>
                      {item.timecode_ms !== null ? (
                        <button
                          className="tag"
                          style={{ cursor: 'pointer', border: 'none' }}
                          onClick={() => {
                            if (videoRef.current) {
                              videoRef.current.currentTime = (item.timecode_ms ?? 0) / 1000;
                              videoRef.current.play().catch(() => undefined);
                            }
                          }}
                        >
                          <Clock size={12} /> {formatTimecode(item.timecode_ms)}
                        </button>
                      ) : null}
                    </div>
                    <div>{item.body}</div>
                  </div>
                </div>
              ))}
            </div>
          )}

          <div className="stack" style={{ gap: 8 }}>
            {file.kind === 'video' ? (
              <div className="row" style={{ gap: 8 }}>
                <Button
                  variant="secondary"
                  size="small"
                  onClick={() => {
                    const current = videoRef.current?.currentTime ?? 0;
                    setTimecode(Math.round(current * 1000));
                  }}
                >
                  <Clock size={16} />
                  在当前时间点评论
                </Button>
                {timecode !== null ? (
                  <span className="tag">时间点 {formatTimecode(timecode)}</span>
                ) : null}
              </div>
            ) : null}
            <div className="row">
              <input
                className="input"
                placeholder="写下你的意见…"
                value={comment}
                onChange={(event) => setComment(event.target.value)}
              />
              <Button size="small" onClick={sendComment} loading={busy} disabled={!comment.trim()}>
                <MessageSquarePlus size={16} />
                发送
              </Button>
            </div>
          </div>
        </Card>
      ) : (
        <Card>
          <Empty title="这个版本没有文件" />
        </Card>
      )}

      <Card className="stack" compact>
        <h3>整个版本</h3>
        <p className="muted small">
          全部文件都通过后，创作者才能正式交付这个版本。你也可以在这里一次性给出结论。
        </p>
        <div className="row" style={{ gap: 8 }}>
          <Button variant="mint" onClick={() => setAllDecision('approved')} loading={busy}>
            <CheckCircle2 size={18} />
            全部通过
          </Button>
          <Button variant="danger" onClick={() => setAllDecision('changes_requested')} loading={busy}>
            <XCircle size={18} />
            全部需要修改
          </Button>
        </div>
      </Card>
    </div>
  );
}
