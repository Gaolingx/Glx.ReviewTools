import React, { useEffect, useState } from 'react';
import { Download, Info } from 'lucide-react';
import { Button, Notice } from './components';
import { humanBytes, kindLabel } from './format';
import type { VersionFile } from './types';

interface FilePreviewProps {
  file: VersionFile;
  url: string;
  downloadUrl?: string;
  canDownload: boolean;
  videoRef?: React.RefObject<HTMLVideoElement | null>;
  onVideoTime?: (seconds: number) => void;
}

export function FilePreview({
  file,
  url,
  downloadUrl,
  canDownload,
  videoRef,
  onVideoTime,
}: FilePreviewProps) {
  const [text, setText] = useState<string | null>(null);
  const [textError, setTextError] = useState<string | null>(null);

  useEffect(() => {
    if (file.kind !== 'text') return;
    let cancelled = false;
    setText(null);
    setTextError(null);
    fetch(url)
      .then((response) => {
        if (!response.ok) throw new Error(`无法读取内容（${response.status}）`);
        return response.text();
      })
      .then((value) => {
        if (!cancelled) setText(value.length > 400_000 ? `${value.slice(0, 400_000)}\n…（内容过长，已截断）` : value);
      })
      .catch((error: Error) => {
        if (!cancelled) setTextError(error.message);
      });
    return () => {
      cancelled = true;
    };
  }, [file.id, file.kind, url]);

  const downloadButton = canDownload && downloadUrl ? (
    <Button variant="secondary" size="small" onClick={() => window.open(downloadUrl, '_blank')}>
      <Download size={16} />
      下载到本机
    </Button>
  ) : null;

  if (file.kind === 'image') {
    return (
      <div className="preview-box">
        <img src={url} alt={file.name} className="preview-image" />
      </div>
    );
  }

  if (file.kind === 'video') {
    return (
      <div className="preview-box">
        <video
          ref={videoRef as React.RefObject<HTMLVideoElement>}
          className="preview-video"
          src={url}
          controls
          playsInline
          preload="metadata"
          onTimeUpdate={(event) => onVideoTime?.(event.currentTarget.currentTime)}
        />
      </div>
    );
  }

  if (file.kind === 'audio') {
    return (
      <div className="preview-box">
        <audio src={url} controls className="preview-audio" preload="metadata" />
      </div>
    );
  }

  if (file.kind === 'pdf') {
    return (
      <div className="preview-box">
        <iframe className="preview-pdf" src={url} title={file.name} />
      </div>
    );
  }

  if (file.kind === 'text') {
    if (textError) {
      return <Notice tone="error">{textError}</Notice>;
    }
    if (text === null) {
      return <p className="muted">正在读取内容…</p>;
    }
    if (file.name.toLowerCase().endsWith('.csv')) {
      return <CsvTable content={text} />;
    }
    return <pre className="preview-text">{text}</pre>;
  }

  return (
    <div className="stack">
      <Notice>
        <Info size={18} style={{ flex: 'none', marginTop: 2 }} />
        <div className="stack" style={{ gap: 4 }}>
          <div>
            <strong>{kindLabel(file.kind)}</strong> 无法直接在浏览器里预览。
          </div>
          <div className="muted small">
            {file.name} · {humanBytes(file.size)}
          </div>
        </div>
      </Notice>
      {canDownload ? (
        downloadButton
      ) : (
        <Notice tone="amber">
          创作者没有为这台设备开启下载权限。如果需要查看这个文件，请让创作者在“设备”页面开启下载权限。
        </Notice>
      )}
    </div>
  );
}

function CsvTable({ content }: { content: string }) {
  const rows = content
    .split(/\r?\n/)
    .filter((line) => line.trim().length > 0)
    .slice(0, 200)
    .map((line) => line.split(','));
  if (rows.length === 0) return <p className="muted">这个表格是空的。</p>;
  const [header, ...body] = rows;
  return (
    <div className="preview-table-wrap">
      <table className="preview-table">
        <thead>
          <tr>
            {header.map((cell, index) => (
              <th key={index}>{cell}</th>
            ))}
          </tr>
        </thead>
        <tbody>
          {body.map((row, rowIndex) => (
            <tr key={rowIndex}>
              {row.map((cell, cellIndex) => (
                <td key={cellIndex}>{cell}</td>
              ))}
            </tr>
          ))}
        </tbody>
      </table>
    </div>
  );
}
