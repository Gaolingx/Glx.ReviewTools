import { useCallback, useEffect, useState } from 'react';
import { ClipboardList, MessageSquare } from 'lucide-react';
import type { ApiClient } from '../../shared/api';
import { errorMessage } from '../../shared/api';
import { Button, Card, Empty, Loading, Notice, Pill } from '../../shared/components';
import { formatTime, humanBytes } from '../../shared/format';
import type { ReviewTask } from '../../shared/types';

export function TasksView({ api }: { api: ApiClient }) {
  const [tasks, setTasks] = useState<ReviewTask[]>([]);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);

  const load = useCallback(async () => {
    try {
      const result = await api.get<ReviewTask[]>('/api/review/tasks');
      setTasks(result);
      setError(null);
    } catch (err) {
      setError(errorMessage(err));
    } finally {
      setLoading(false);
    }
  }, [api]);

  useEffect(() => {
    load();
    const onChange = () => load();
    window.addEventListener('glx:review-changed', onChange);
    return () => window.removeEventListener('glx:review-changed', onChange);
  }, [load]);

  if (loading) return <Loading />;
  if (error) return <Notice tone="error">{error}</Notice>;

  if (tasks.length === 0) {
    return (
      <Card>
        <Empty
          icon={<ClipboardList size={26} />}
          title="还没有分配给你的审核任务"
          description="创作者提交审核后，任务会自动出现在这里。"
          action={<Button onClick={load}>刷新</Button>}
        />
      </Card>
    );
  }

  return (
    <div className="stack">
      <h1>审核任务</h1>
      {tasks.map((task) => (
        <Card
          key={task.version.id}
          data-testid="task-card"
          compact
          lift
          className="stack"
          style={{ cursor: 'pointer', gap: 12 }}
          onClick={() => (window.location.hash = `/versions/${task.version.id}`)}
        >
          <div className="row-between">
            <div className="stack" style={{ gap: 2 }}>
              <div className="card-title">{task.project_name}</div>
              <div className="small muted">
                {task.version.label} · {formatTime(task.version.created_at)}
              </div>
            </div>
            <div className="stack" style={{ alignItems: 'flex-end', gap: 6 }}>
              <Pill status={task.version.status} />
              {task.is_latest ? (
                <span className="tag">当前版本</span>
              ) : (
                <span className="tag">历史版本</span>
              )}
            </div>
          </div>
          {task.version.note ? <div>{task.version.note}</div> : null}
          <div className="row" style={{ gap: 8 }}>
            <span className="tag">{task.version.file_count} 个文件</span>
            <span className="tag">{humanBytes(task.version.total_bytes)}</span>
            {task.my_pending_files > 0 ? (
              <span className="tag" style={{ background: 'rgba(245,158,11,0.16)', color: '#b45309' }}>
                待你审核 {task.my_pending_files} 个
              </span>
            ) : (
              <span className="tag" style={{ background: 'rgba(16,185,129,0.14)', color: '#059669' }}>
                你已审核完毕
              </span>
            )}
            {task.comment_count > 0 ? (
              <span className="tag">
                <MessageSquare size={12} /> {task.comment_count} 条评论
              </span>
            ) : null}
          </div>
        </Card>
      ))}
    </div>
  );
}
