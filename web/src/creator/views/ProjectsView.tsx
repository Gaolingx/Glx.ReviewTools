import { useEffect, useState } from 'react';
import { FolderPlus, FolderSearch, Layers, Sparkles } from 'lucide-react';
import { ApiError, errorMessage } from '../../shared/api';
import { isDesktop, pickFolder } from '../../shared/bridge';
import { Button, Card, Empty, Field, IconChip, Notice, PageHeader, Pill } from '../../shared/components';
import { formatTime, humanBytes, todayString } from '../../shared/format';
import type { Project } from '../../shared/types';
import { useApp } from '../App';
import { FolderPicker } from '../components/FolderPicker';

interface ProjectPreview {
  folder_path: string;
  exists: boolean;
  existing_project: Project | null;
}

export function ProjectsView() {
  const { api, status, projects, refreshProjects, notify } = useApp();
  const [date, setDate] = useState(todayString());
  const [brand, setBrand] = useState('');
  const [name, setName] = useState('');
  const [preview, setPreview] = useState<ProjectPreview | null>(null);
  const [conflict, setConflict] = useState<ProjectPreview | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [adopting, setAdopting] = useState(false);

  const workspace = status?.workspace ?? null;

  useEffect(() => {
    if (!workspace) return;
    if (!name.trim()) {
      setPreview(null);
      return;
    }
    let cancelled = false;
    const timer = window.setTimeout(async () => {
      try {
        const result = await api.post<ProjectPreview>('/api/projects/preview', {
          project_date: date,
          brand,
          name,
        });
        if (!cancelled) setPreview(result);
      } catch {
        if (!cancelled) setPreview(null);
      }
    }, 250);
    return () => {
      cancelled = true;
      window.clearTimeout(timer);
    };
  }, [api, workspace, date, brand, name]);

  async function create(onConflict?: 'use_existing') {
    setBusy(true);
    setError(null);
    try {
      const project = await api.post<Project>('/api/projects', {
        project_date: date,
        brand,
        name,
        on_conflict: onConflict,
      });
      await refreshProjects();
      setConflict(null);
      setName('');
      setBrand('');
      notify(`项目「${project.name}」已就绪`, 'mint');
      window.location.hash = `/projects/${project.id}`;
    } catch (err) {
      if (err instanceof ApiError && err.code === 'conflict') {
        const detail = err.detail as ProjectPreview;
        setConflict(detail);
      } else {
        setError(errorMessage(err));
      }
    } finally {
      setBusy(false);
    }
  }

  async function adopt(path: string) {
    setBusy(true);
    setError(null);
    try {
      const project = await api.post<Project>('/api/projects/adopt', { folder_path: path });
      await refreshProjects();
      setAdopting(false);
      notify(`已接入项目「${project.name}」`, 'mint');
      window.location.hash = `/projects/${project.id}`;
    } catch (err) {
      setError(errorMessage(err));
    } finally {
      setBusy(false);
    }
  }

  async function adoptNative() {
    const path = await pickFolder('选择已有的项目文件夹');
    if (path) await adopt(path);
  }

  if (!workspace) {
    return (
      <>
        <PageHeader title="项目" />
        <Card>
          <Empty
            icon={<Sparkles size={26} />}
            title="还没有选择工作区"
            description="项目会保存在工作区里。请先到“工作区”页面选择一个文件夹。"
            action={
              <Button onClick={() => (window.location.hash = '/workspace')}>去选择工作区</Button>
            }
          />
        </Card>
      </>
    );
  }

  return (
    <>
      <PageHeader
        title="项目"
        description="一个项目对应工作区里的一个文件夹。每次提审都会生成独立版本，不会覆盖历史。"
        actions={
          isDesktop() ? (
            <Button variant="secondary" onClick={adoptNative} loading={busy}>
              <FolderSearch size={18} />
              选择已有项目文件夹
            </Button>
          ) : (
            <Button variant="secondary" onClick={() => setAdopting(true)}>
              <FolderSearch size={18} />
              选择已有项目文件夹
            </Button>
          )
        }
      />

      {error ? <Notice tone="error">{error}</Notice> : null}

      <Card className="stack">
        <div className="card-header" style={{ marginBottom: 0 }}>
          <IconChip size="lg">
            <FolderPlus size={26} />
          </IconChip>
          <div>
            <div className="card-title">新建项目</div>
            <div className="card-desc">填写后可以直接看到项目将被保存在哪里。</div>
          </div>
        </div>

        <div className="grid" style={{ gridTemplateColumns: 'repeat(auto-fit, minmax(220px, 1fr))' }}>
          <Field label="日期">
            <input
              className="input"
              type="date"
              value={date}
              onChange={(event) => setDate(event.target.value)}
            />
          </Field>
          <Field label="品牌">
            <input
              className="input"
              placeholder="例如：星野"
              value={brand}
              onChange={(event) => setBrand(event.target.value)}
            />
          </Field>
          <Field label="项目名称">
            <input
              className="input"
              placeholder="例如：春季新品"
              value={name}
              onChange={(event) => setName(event.target.value)}
            />
          </Field>
        </div>

        {preview ? (
          <Notice tone={preview.exists ? 'amber' : 'mint'}>
            <div className="stack" style={{ gap: 4 }}>
              <div>
                {preview.exists ? '这个位置已经存在同名文件夹：' : '项目将保存在：'}
              </div>
              <div className="mono">{preview.folder_path}</div>
              {preview.exists ? (
                <div>创建时需要你明确选择是使用已有项目，还是换一个名称。</div>
              ) : null}
            </div>
          </Notice>
        ) : (
          <p className="muted">填写项目名称后，这里会显示保存位置。</p>
        )}

        <div className="row">
          <Button onClick={() => create()} loading={busy} disabled={!name.trim()}>
            <FolderPlus size={18} />
            创建项目
          </Button>
        </div>
      </Card>

      {conflict ? (
        <Card className="stack">
          <h2>已经有一个同名文件夹</h2>
          <p className="muted">
            系统不会覆盖已有内容。请选择是继续使用这个已有项目，还是返回修改名称。
          </p>
          <div className="mono muted">{conflict.folder_path}</div>
          {conflict.existing_project ? (
            <Notice>
              这个文件夹已经是一个项目「{conflict.existing_project.name}」，包含{' '}
              {conflict.existing_project.version_count} 个版本。
            </Notice>
          ) : (
            <Notice>这个文件夹还没有被登记为项目，可以直接接入继续使用。</Notice>
          )}
          <div className="row">
            <Button onClick={() => create('use_existing')} loading={busy}>
              使用这个已有项目
            </Button>
            <Button variant="secondary" onClick={() => setConflict(null)}>
              返回修改名称
            </Button>
          </div>
        </Card>
      ) : null}

      <div className="stack">
        <h2>已有项目</h2>
        {projects.length === 0 ? (
          <Card>
            <Empty
              icon={<Layers size={26} />}
              title="还没有项目"
              description="创建一个新项目，或者选择一个已有的项目文件夹继续工作。"
            />
          </Card>
        ) : null}
        <div className="grid">
          {projects.map((project) => (
            <Card
              key={project.id}
              data-testid="project-card"
              lift
              compact
              className="stack clickable"
              style={{ cursor: 'pointer', gap: 12 }}
              onClick={() => (window.location.hash = `/projects/${project.id}`)}
            >
              <div className="row-between">
                <div className="card-title">{project.name}</div>
                {project.latest_version ? (
                  <Pill status={project.latest_version.status} />
                ) : (
                  <span className="pill">还没有提审</span>
                )}
              </div>
              <div className="muted small">
                {[project.project_date, project.brand].filter(Boolean).join(' · ') || '未填写日期与品牌'}
              </div>
              <div className="mono small muted">{project.folder_path}</div>
              <div className="row" style={{ gap: 8 }}>
                <span className="tag">{project.version_count} 个版本</span>
                {project.latest_version ? (
                  <span className="tag">
                    最新 {project.latest_version.label} · {humanBytes(project.latest_version.total_bytes)}
                  </span>
                ) : null}
                {project.latest_version ? (
                  <span className="tag">{formatTime(project.latest_version.created_at)}</span>
                ) : null}
              </div>
            </Card>
          ))}
        </div>
      </div>

      {adopting ? (
        <FolderPicker
          title="选择已有项目文件夹"
          description="进入项目文件夹，然后点击“选择当前文件夹”。"
          mode="folder"
          onClose={() => setAdopting(false)}
          onSelectFolder={adopt}
        />
      ) : null}
    </>
  );
}
