import { useState } from 'react';
import { FolderOpen, HardDrive, RefreshCw } from 'lucide-react';
import { errorMessage } from '../../shared/api';
import { isDesktop, openPath, pickFolder } from '../../shared/bridge';
import { Button, Card, Empty, IconChip, Notice, PageHeader } from '../../shared/components';
import { humanBytes } from '../../shared/format';
import { useApp } from '../App';
import { FolderPicker } from '../components/FolderPicker';

export function WorkspaceView() {
  const { api, status, refreshStatus, refreshProjects, notify } = useApp();
  const [picking, setPicking] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const workspace = status?.workspace ?? null;

  async function applyWorkspace(path: string) {
    setBusy(true);
    setError(null);
    try {
      await api.post('/api/admin/workspace', { path });
      await Promise.all([refreshStatus(), refreshProjects()]);
      notify('工作区已切换', 'mint');
      setPicking(false);
    } catch (err) {
      setError(errorMessage(err));
    } finally {
      setBusy(false);
    }
  }

  async function chooseNative() {
    const path = await pickFolder('选择工作区文件夹');
    if (path) await applyWorkspace(path);
  }

  return (
    <>
      <PageHeader
        title="工作区"
        description="工作区是保存所有项目、版本快照和审核记录的文件夹。程序会记住你的选择。"
      />

      {error ? <Notice tone="error">{error}</Notice> : null}

      {workspace ? (
        <Card className="stack">
          <div className="card-header" style={{ marginBottom: 0 }}>
            <IconChip size="lg">
              <HardDrive size={26} />
            </IconChip>
            <div className="stack" style={{ gap: 4 }}>
              <div className="card-title">{workspace.name}</div>
              <div className="mono muted">{workspace.path}</div>
            </div>
          </div>
          <hr className="divider" />
          <div className="row">
            <span className="tag">项目 {workspace.project_count} 个</span>
            <span className="tag">可用空间 {humanBytes(workspace.free_bytes)}</span>
          </div>
          <p className="muted">
            版本快照保存在工作区内的隐藏文件夹中，审核通过的版本和历史评论都会长期保留在这里。
          </p>
          <div className="row">
            {isDesktop() ? (
              <>
                <Button variant="secondary" onClick={() => openPath(workspace.path)}>
                  <FolderOpen size={18} />
                  打开工作区文件夹
                </Button>
                <Button variant="secondary" onClick={chooseNative} loading={busy}>
                  <RefreshCw size={18} />
                  更换工作区
                </Button>
              </>
            ) : (
              <Button variant="secondary" onClick={() => setPicking(true)} loading={busy}>
                <RefreshCw size={18} />
                更换工作区
              </Button>
            )}
          </div>
        </Card>
      ) : (
        <Card>
          <Empty
            icon={<FolderOpen size={26} />}
            title="先选择一个工作区"
            description="工作区用来存放项目文件夹、每次提审的版本快照和审核记录。建议选择一个空间充足的磁盘位置。"
            action={
              <div className="row" style={{ justifyContent: 'center' }}>
                {isDesktop() ? (
                  <Button onClick={chooseNative} loading={busy}>
                    选择工作区文件夹
                  </Button>
                ) : (
                  <Button onClick={() => setPicking(true)} loading={busy}>
                    选择工作区文件夹
                  </Button>
                )}
              </div>
            }
          />
        </Card>
      )}

      {picking ? (
        <FolderPicker
          title="选择工作区"
          description="进入想要使用的文件夹，然后点击“选择当前文件夹”。"
          mode="folder"
          onClose={() => setPicking(false)}
          onSelectFolder={applyWorkspace}
        />
      ) : null}
    </>
  );
}
