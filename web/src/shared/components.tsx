import React from 'react';
import { statusLabel, statusTone } from './format';

export function Card({
  children,
  className = '',
  lift = false,
  compact = false,
  ...rest
}: React.HTMLAttributes<HTMLDivElement> & { lift?: boolean; compact?: boolean }) {
  const classes = ['card', lift ? 'card-lift' : '', compact ? 'card-compact' : '', className]
    .filter(Boolean)
    .join(' ');
  return (
    <div className={classes} {...rest}>
      {children}
    </div>
  );
}

export function IconChip({
  children,
  tone = 'indigo',
  size = 'md',
}: {
  children: React.ReactNode;
  tone?: 'indigo' | 'mint' | 'amber' | 'blossom' | 'slate';
  size?: 'md' | 'lg';
}) {
  const toneClass = tone === 'indigo' ? '' : `chip-${tone}`;
  return <span className={`chip ${size === 'lg' ? 'chip-lg' : ''} ${toneClass}`}>{children}</span>;
}

export function Pill({ status, children }: { status?: string; children?: React.ReactNode }) {
  if (!status) {
    return <span className="pill">{children}</span>;
  }
  const tone = statusTone(status);
  return <span className={`pill pill-${tone}`}>{children ?? statusLabel(status)}</span>;
}

export function Button({
  children,
  variant = 'primary',
  size,
  block,
  loading,
  ...rest
}: React.ButtonHTMLAttributes<HTMLButtonElement> & {
  variant?: 'primary' | 'secondary' | 'ghost' | 'danger' | 'mint';
  size?: 'small';
  block?: boolean;
  loading?: boolean;
}) {
  const classes = [
    'btn',
    `btn-${variant}`,
    size === 'small' ? 'btn-small' : '',
    block ? 'btn-block' : '',
  ]
    .filter(Boolean)
    .join(' ');
  return (
    <button className={classes} {...rest} disabled={rest.disabled || loading}>
      {loading ? <span className="spinner" aria-hidden /> : null}
      {children}
    </button>
  );
}

export function Field({
  label,
  hint,
  children,
}: {
  label: string;
  hint?: React.ReactNode;
  children: React.ReactNode;
}) {
  return (
    <label className="field">
      <span className="label">{label}</span>
      {children}
      {hint ? <span className="small muted">{hint}</span> : null}
    </label>
  );
}

export function Notice({
  tone = 'indigo',
  children,
}: {
  tone?: 'indigo' | 'error' | 'mint' | 'amber';
  children: React.ReactNode;
}) {
  const toneClass = tone === 'indigo' ? '' : `notice-${tone}`;
  return <div className={`notice ${toneClass}`}>{children}</div>;
}

export function Empty({
  icon,
  title,
  description,
  action,
}: {
  icon?: React.ReactNode;
  title: string;
  description?: React.ReactNode;
  action?: React.ReactNode;
}) {
  return (
    <div className="empty">
      {icon ? <IconChip size="lg">{icon}</IconChip> : null}
      <h3>{title}</h3>
      {description ? <p>{description}</p> : null}
      {action}
    </div>
  );
}

export function Loading({ label = '正在加载…' }: { label?: string }) {
  return (
    <div className="empty">
      <span className="spinner" aria-hidden />
      <p className="muted">{label}</p>
    </div>
  );
}

export function Progress({ value, total, tone }: { value: number; total: number; tone?: 'mint' }) {
  const percent = total > 0 ? Math.min(100, Math.round((value / total) * 100)) : 0;
  return (
    <div className="progress" role="progressbar" aria-valuenow={percent} aria-valuemin={0} aria-valuemax={100}>
      <div className={`progress-bar ${tone ?? ''}`} style={{ width: `${percent}%` }} />
    </div>
  );
}

export function Modal({
  title,
  description,
  onClose,
  children,
  footer,
}: {
  title: string;
  description?: React.ReactNode;
  onClose: () => void;
  children: React.ReactNode;
  footer?: React.ReactNode;
}) {
  React.useEffect(() => {
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key === 'Escape') onClose();
    };
    window.addEventListener('keydown', onKeyDown);
    return () => window.removeEventListener('keydown', onKeyDown);
  }, [onClose]);

  return (
    <div className="modal-backdrop" onClick={onClose} role="presentation">
      <div
        className="modal"
        role="dialog"
        aria-modal="true"
        aria-label={title}
        onClick={(event) => event.stopPropagation()}
      >
        <div className="row-between">
          <h2>{title}</h2>
          <Button variant="ghost" size="small" onClick={onClose}>
            关闭
          </Button>
        </div>
        {description ? <p className="muted">{description}</p> : null}
        {children}
        {footer ? <div className="row-between">{footer}</div> : null}
      </div>
    </div>
  );
}

export function PageHeader({
  title,
  description,
  actions,
}: {
  title: string;
  description?: React.ReactNode;
  actions?: React.ReactNode;
}) {
  return (
    <div className="row-between">
      <div className="stack" style={{ gap: 8 }}>
        <h1>{title}</h1>
        {description ? <p className="muted">{description}</p> : null}
      </div>
      {actions ? <div className="row">{actions}</div> : null}
    </div>
  );
}
