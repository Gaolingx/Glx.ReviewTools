export function humanBytes(bytes: number): string {
  if (!Number.isFinite(bytes) || bytes < 0) return '-';
  const units = ['B', 'KB', 'MB', 'GB', 'TB'];
  let value = bytes;
  let index = 0;
  while (value >= 1024 && index < units.length - 1) {
    value /= 1024;
    index += 1;
  }
  return index === 0 ? `${bytes} B` : `${value.toFixed(1)} ${units[index]}`;
}

export function formatTime(iso: string | null | undefined): string {
  if (!iso) return '-';
  const date = new Date(iso);
  if (Number.isNaN(date.getTime())) return iso;
  return date.toLocaleString('zh-CN', {
    year: 'numeric',
    month: '2-digit',
    day: '2-digit',
    hour: '2-digit',
    minute: '2-digit',
  });
}

export function formatTimecode(ms: number | null | undefined): string {
  if (ms === null || ms === undefined) return '';
  const totalSeconds = Math.floor(ms / 1000);
  const minutes = Math.floor(totalSeconds / 60);
  const seconds = totalSeconds % 60;
  return `${String(minutes).padStart(2, '0')}:${String(seconds).padStart(2, '0')}`;
}

export function todayString(): string {
  const now = new Date();
  const month = String(now.getMonth() + 1).padStart(2, '0');
  const day = String(now.getDate()).padStart(2, '0');
  return `${now.getFullYear()}-${month}-${day}`;
}

export function statusLabel(status: string): string {
  switch (status) {
    case 'approved':
      return '审核通过';
    case 'changes_requested':
      return '需要修改';
    case 'submitted':
      return '审核中';
    case 'pending':
      return '待审核';
    case 'completed':
      return '已完成';
    case 'failed':
      return '失败';
    case 'transferring':
      return '传输中';
    case 'preparing':
      return '准备中';
    case 'receiving':
      return '接收中';
    case 'authorized':
      return '已授权';
    case 'revoked':
      return '已取消授权';
    default:
      return status;
  }
}

export function statusTone(status: string): 'mint' | 'amber' | 'blossom' | 'indigo' | 'slate' {
  switch (status) {
    case 'approved':
    case 'completed':
    case 'authorized':
      return 'mint';
    case 'changes_requested':
    case 'failed':
    case 'revoked':
      return 'blossom';
    case 'submitted':
    case 'transferring':
    case 'receiving':
    case 'preparing':
      return 'indigo';
    case 'pending':
      return 'amber';
    default:
      return 'slate';
  }
}

export function kindLabel(kind: string): string {
  switch (kind) {
    case 'image':
      return '图片';
    case 'video':
      return '视频';
    case 'audio':
      return '音频';
    case 'pdf':
      return 'PDF';
    case 'text':
      return '文本';
    case 'office':
      return '办公文档';
    case 'archive':
      return '压缩包';
    default:
      return '其他文件';
  }
}

export function platformLabel(platform: string): string {
  if (!platform) return '未知设备';
  const lower = platform.toLowerCase();
  if (lower.includes('iphone') || lower.includes('ipad') || lower.includes('ios')) return 'iPhone / iPad';
  if (lower.includes('android')) return 'Android 手机';
  if (lower.includes('mac')) return 'Mac';
  if (lower.includes('win')) return 'Windows 电脑';
  if (lower.includes('linux')) return 'Linux 电脑';
  return platform;
}

export function detectPlatform(): string {
  const ua = navigator.userAgent;
  if (/iPhone|iPad|iPod/i.test(ua)) return 'iOS';
  if (/Android/i.test(ua)) return 'Android';
  if (/Mac OS X/i.test(ua)) return 'macOS';
  if (/Windows/i.test(ua)) return 'Windows';
  if (/Linux/i.test(ua)) return 'Linux';
  return '浏览器';
}
