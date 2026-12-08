import { useCallback, useEffect, useState } from 'react';
import { ArrowUp, Check, FileText, Folder } from 'lucide-react';
import { errorMessage } from '../../shared/api';
import { Button, Loading, Modal, Notice } from '../../shared/components';
import { humanBytes, kindLabel } from '../../shared/format';
import type { FsEntry, FsListing } from '../../shared/types';
import { useApp } from '../App';

interface FolderPickerProps {
  title: string;
  description?: string;
  mode: 'folder' | 'items';
  onClose: () => void;
  onSelectFolder?: (path: string) => void;
  onSelectItems?: (items: Array<{ path: string; is_dir: boolean }>) => void;
}

/**
 * 图形化文件选择器：不需要用户手动输入路径。
 * 桌面端通常使用系统原生对话框，这里是浏览器模式下的等价能力。
 */
export function FolderPicker({
  title,
  description,
  mode,
  onClose,
  onSelectFolder,
  onSelectItems,
}: FolderPickerProps) {
  const { api } = useApp();
  const [listing, setListing] = useState<FsListing | null>(null);
  const [roots, setRoots] = useState<FsEntry[]>([]);
  const [error, setError] = useState<string | null>(null);
  const [loading, setLoading] = useState(true);
  const [selected, setSelected] = useState<Record<string, boolean>>({});

  const load = useCallback(
    async (path?: string) => {
      setLoading(true);
      setError(null);
      try {
        const query = path ? `?path=${encodeURIComponent(path)}` : '';
        const result = await api.get<FsListing>(`/api/fs/list${query}`);
        setListing(result);
      } catch (err) {
        setError(errorMessage(err));
      } finally {
        setLoading(false);
      }
    },
    [api],
  );

  useEffect(() => {
    api
      .get<FsEntry[]>('/api/fs/roots')
      .then(setRoots)
      .catch(() => setRoots([]));
    load();
  }, [api, load]);

  const toggle = (entry: FsEntry) => {
    setSelected((current) => ({ ...current, [entry.path]: !current[entry.path] }));
  };

  const chosen = Object.entries(selected)
    .filter(([, value]) => value)
    .map(([path]) => path);

  return (
    <Modal
      title={title}
      description={description}
      onClose={onClose}
      footer={
        <>
          <Button variant="ghost" onClick={onClose}>
            取消
          </Button>
          {mode === 'folder' ? (
            <Button
              onClick={() => listing && onSelectFolder?.(listing.path)}
              disabled={!listing}
            >
              <Check size={18} />
              选择当前文件夹
            </Button>
          ) : (
            <Button
              onClick={() =>
                onSelectItems?.(
                  chosen.map((path) => ({
                    path,
                    is_dir: listing?.entries.find((e) => e.path === path)?.is_dir ?? false,
                  })),
                )
              }
              disabled={chosen.length === 0}
            >
              <Check size={18} />
              选择已选的 {chosen.length} 项
            </Button>
          )}
        </>
      }
    >
      {roots.length > 0 ? (
        <div className="row" style={{ gap: 8 }}>
          {roots.map((root) => (
            <Button
              key={root.path}
              variant="secondary"
              size="small"
              onClick={() => load(root.path)}
            >
              {root.name}
            </Button>
          ))}
        </div>
      ) : null}

      <div className="row-between">
        <div className="mono muted" style={{ flex: 1 }}>
          {listing?.path ?? '正在读取…'}
        </div>
        <Button
          variant="ghost"
          size="small"
          disabled={!listing?.parent}
          onClick={() => listing?.parent && load(listing.parent)}
        >
          <ArrowUp size={16} />
          上一级
        </Button>
      </div>

      {error ? <Notice tone="error">{error}</Notice> : null}
      {loading ? <Loading /> : null}

      {!loading && listing ? (
        <div className="list scroll-y" style={{ maxHeight: 340 }}>
          {listing.entries.length === 0 ? (
            <p className="muted" style={{ padding: 16 }}>
              这个文件夹是空的。
            </p>
          ) : null}
          {listing.entries.map((entry) => {
            const isSelected = Boolean(selected[entry.path]);
            return (
              <div
                key={entry.path}
                className={`list-item clickable ${isSelected ? 'selected' : ''}`}
                onClick={() => (entry.is_dir && mode === 'folder' ? load(entry.path) : toggle(entry))}
                onDoubleClick={() => entry.is_dir && load(entry.path)}
              >
                <span className={`chip ${entry.is_dir ? '' : 'chip-slate'}`}>
                  {entry.is_dir ? <Folder size={18} /> : <FileText size={18} />}
                </span>
                <div style={{ flex: 1, minWidth: 0 }}>
                  <div style={{ fontWeight: 500, wordBreak: 'break-all' }}>{entry.name}</div>
                  <div className="small muted">
                    {entry.is_dir
                      ? '文件夹'
                      : `${kindLabel(entry.kind ?? 'other')} · ${humanBytes(entry.size)}`}
                  </div>
                </div>
                {mode === 'items' ? (
                  <Button
                    variant={isSelected ? 'primary' : 'secondary'}
                    size="small"
                    onClick={(event) => {
                      event.stopPropagation();
                      toggle(entry);
                    }}
                  >
                    {isSelected ? '已选' : '选择'}
                  </Button>
                ) : null}
              </div>
            );
          })}
        </div>
      ) : null}
    </Modal>
  );
}
