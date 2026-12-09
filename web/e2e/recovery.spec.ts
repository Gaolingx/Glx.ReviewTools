import { spawn, type ChildProcess } from 'node:child_process';
import { createHash } from 'node:crypto';
import fs from 'node:fs';
import http from 'node:http';
import net from 'node:net';
import os from 'node:os';
import path from 'node:path';
import { once } from 'node:events';
import { expect, test, type Page } from '@playwright/test';
import type { Delivery, VersionDetail } from '../src/shared/types';
import { projectRoot, waitForHealth } from './global-setup';

let base = '';
const receiverBase = 'http://127.0.0.1:19102';
type Fault = 'none' | 'interrupt' | 'hold' | 'storage';

let root: string;
let server: ChildProcess;
let receiver: ChildProcess;
let proxy: http.Server;
let proxyPort: number;
let admin: string;
let projectId: string;
let version: VersionDetail;
let content: Buffer;
let fault: Fault;
let ranges: string[];
let held: boolean;

function start(name: string, args: string[]): ChildProcess {
  return spawn(path.join(projectRoot, 'target', 'debug', `${name}${process.platform === 'win32' ? '.exe' : ''}`), args, {
    stdio: 'ignore', windowsHide: true,
  });
}

async function stop(child: ChildProcess | undefined): Promise<void> {
  if (!child || child.exitCode !== null || child.signalCode !== null) return;
  const exited = once(child, 'exit');
  child.kill('SIGKILL');
  await exited;
}

async function startCreator(): Promise<ChildProcess> {
  const listener = net.createServer();
  listener.listen(0, '127.0.0.1');
  await once(listener, 'listening');
  const address = listener.address();
  if (!address || typeof address === 'string') throw new Error('无法分配创作者服务端口');
  await new Promise<void>((resolve) => listener.close(() => resolve()));
  base = `http://127.0.0.1:${address.port}`;
  return start('review-server', ['--port', String(address.port), '--data-dir', path.join(root, 'server'), '--workspace', path.join(root, 'workspace')]);
}

function startReceiver(): ChildProcess {
  return start('receiver-service', ['--port', '19102', '--data-dir', path.join(root, 'receiver'), '--receive-root', path.join(root, 'received'), '--auto-approve']);
}

async function api<T>(pathname: string, body?: unknown, token = admin): Promise<T> {
  const response = await fetch(`${base}${pathname}`, {
    method: body === undefined ? 'GET' : 'POST',
    headers: { Authorization: `Bearer ${token}`, 'Content-Type': 'application/json' },
    body: body === undefined ? undefined : JSON.stringify(body),
  });
  expect(response.ok, `${pathname}: ${response.status} ${response.ok ? '' : await response.text()}`).toBe(true);
  return response.json() as Promise<T>;
}

async function openDelivery(page: Page): Promise<void> {
  await page.goto(`${base}/creator?token=${admin}#/projects/${projectId}?tab=deliver`);
  await expect(page.getByRole('button', { name: '确认正式交付' })).toBeVisible();
}

async function lastDelivery(): Promise<Delivery> {
  const deliveries = await api<Delivery[]>('/api/deliveries');
  expect(deliveries).toHaveLength(1);
  return deliveries[0];
}

async function expectNoSuccess(): Promise<void> {
  const delivery = await lastDelivery();
  expect(delivery.status).not.toBe('completed');
  expect(delivery.target_path).toBeNull();
  const manifests = fs.readdirSync(path.join(root, 'received'), { recursive: true })
    .filter((name) => String(name).endsWith('交付清单.json'));
  expect(manifests).toHaveLength(0);
}

async function expectSuccess(page: Page): Promise<void> {
  await expect(page.getByText('交付成功，文件保存在接收电脑的：')).toBeVisible();
  const delivery = await lastDelivery();
  expect(delivery.status).toBe('completed');
  expect(delivery.error).toBeNull();
  expect(delivery.transferred_bytes).toBe(content.length);
  const target = delivery.target_path!;
  const actual = fs.readFileSync(path.join(target, '恢复验证.bin'));
  const digest = (bytes: Buffer) => createHash('sha256').update(bytes).digest('hex');
  expect(digest(actual)).toBe(digest(content));
  expect(digest(actual)).toBe(version.files[0].sha256);
  expect(fs.existsSync(path.join(target, '交付清单.json'))).toBe(true);
  const config = JSON.parse(fs.readFileSync(path.join(root, 'receiver', 'receiver.json'), 'utf8'));
  const response = await fetch(`${receiverBase}/local/status`, { headers: { Authorization: `Bearer ${config.admin_token}` } });
  const remote = await response.json() as { deliveries: Array<{ status: string; error: string | null }> };
  expect(remote.deliveries).toHaveLength(1);
  expect(remote.deliveries[0].status).toBe('completed');
  expect(remote.deliveries[0].error).toBeNull();
}

test.describe('异常恢复：真实服务、故障注入与页面重试', () => {
  test.beforeEach(async () => {
    root = fs.mkdtempSync(path.join(os.tmpdir(), 'glx-recovery-'));
    for (const folder of ['workspace', 'received']) fs.mkdirSync(path.join(root, folder));
    fault = 'none';
    ranges = [];
    held = false;
    server = await startCreator();
    receiver = startReceiver();
    await waitForHealth(`${base}/api/health`);
    await expect.poll(() => fs.existsSync(path.join(root, 'receiver', 'receiver.json'))).toBe(true);
    admin = JSON.parse(fs.readFileSync(path.join(root, 'server', 'server.json'), 'utf8')).admin_token;
    const receiverAdmin = JSON.parse(fs.readFileSync(path.join(root, 'receiver', 'receiver.json'), 'utf8')).admin_token as string;
    await expect.poll(async () => {
      try { return (await fetch(`${receiverBase}/local/status`, { headers: { Authorization: `Bearer ${receiverAdmin}` } })).status; }
      catch { return 0; }
    }).toBe(200);

    proxy = http.createServer((request, response) => {
      if (fault === 'storage' && request.method === 'POST' && request.url === '/v1/deliveries') {
        request.resume();
        response.writeHead(507, { 'Content-Type': 'application/json' });
        response.end(JSON.stringify({ error: { code: 'insufficient_storage', message: '接收电脑的磁盘空间不足，请清理空间后重试。' } }));
        return;
      }
      if (request.method === 'PUT') {
        const range = String(request.headers['content-range']);
        ranges.push(range);
        if (!range.startsWith('bytes 0-') && (fault === 'interrupt' || fault === 'hold')) {
          if (fault === 'interrupt') request.socket.destroy();
          else { held = true; request.resume(); }
          return;
        }
      }
      const upstream = http.request(`${receiverBase}${request.url}`, { method: request.method, headers: request.headers }, (reply) => {
        response.writeHead(reply.statusCode ?? 502, reply.headers);
        reply.pipe(response);
      });
      upstream.on('error', () => { response.writeHead(502); response.end(); });
      request.on('aborted', () => upstream.destroy());
      request.pipe(upstream);
    });
    proxy.listen(0, '127.0.0.1');
    await once(proxy, 'listening');
    const address = proxy.address();
    if (!address || typeof address === 'string') throw new Error('故障代理没有监听端口');
    proxyPort = address.port;

    const status = await api<{ pairing: { code: string } }>('/api/admin/status');
    const reviewer = await api<{ device_id: string; token: string }>('/api/review/join', {
      code: status.pairing.code, device_name: '恢复验证手机', platform: 'E2E',
    });
    await api(`/api/devices/${reviewer.device_id}/authorize`, {});
    const project = await api<{ id: string }>('/api/projects', { project_date: '2026-12-09', brand: '可靠性', name: '恢复验证' });
    projectId = project.id;
    content = Buffer.alloc(9 * 1024 * 1024);
    for (let i = 0; i < content.length; i += 1) content[i] = i % 251;
    const source = path.join(root, '恢复验证.bin');
    fs.writeFileSync(source, content);
    version = await api<VersionDetail>(`/api/projects/${projectId}/versions`, {
      items: [{ path: source, is_dir: false }], reviewer_device_ids: [reviewer.device_id],
    });
    await api(`/api/review/versions/${version.version.id}/decision`, { decision: 'approved' }, reviewer.token);
    await api('/api/devices/receivers/connect', { host: '127.0.0.1', port: proxyPort });
  });

  test.afterEach(async () => {
    await stop(server);
    await stop(receiver);
    if (proxy) {
      proxy.closeAllConnections();
      await new Promise<void>((resolve) => proxy.close(() => resolve()));
    }
    fs.rmSync(root, { recursive: true, force: true });
  });

  test('传输中断显示原因，点击继续传输从已确认偏移恢复且哈希一致', async ({ page }) => {
    fault = 'interrupt';
    await openDelivery(page);
    await page.getByRole('button', { name: '确认正式交付' }).click();
    await expect(page.getByText(/交付失败：.*连接中断/)).toBeVisible();
    const failed = await lastDelivery();
    expect(failed.transferred_bytes).toBe(4 * 1024 * 1024);
    await expectNoSuccess();
    ranges = [];
    fault = 'none';
    await page.getByRole('button', { name: '继续传输' }).click();
    await expectSuccess(page);
    expect(ranges[0]).toMatch(/^bytes 4194304-/);
  });

  test('传输中创作者进程退出，重启后保留记录并从断点继续', async ({ page }) => {
    fault = 'hold';
    await openDelivery(page);
    await page.getByRole('button', { name: '确认正式交付' }).click();
    await expect.poll(() => held).toBe(true);
    const before = await lastDelivery();
    expect(before.status).toBe('transferring');
    expect(before.transferred_bytes).toBe(4 * 1024 * 1024);
    await stop(server);
    proxy.closeAllConnections();
    fault = 'none';
    ranges = [];
    server = await startCreator();
    await waitForHealth(`${base}/api/health`);
    await openDelivery(page);
    await expect(page.getByText(/交付失败：.*服务.*中断/)).toBeVisible();
    expect((await lastDelivery()).id).toBe(before.id);
    await expectNoSuccess();
    await page.getByRole('button', { name: '继续传输' }).click();
    await expectSuccess(page);
    expect(ranges[0]).toMatch(/^bytes 4194304-/);
  });

  test('接收端离线不产生成功记录，重新上线后可交付', async ({ page }) => {
    await stop(receiver);
    await openDelivery(page);
    await page.getByRole('button', { name: '确认正式交付' }).click();
    await expect(page.getByText(/接收电脑拒绝了请求|接收电脑无响应/)).toBeVisible();
    expect(await api<Delivery[]>('/api/deliveries')).toHaveLength(0);
    await expect(page.getByText('交付成功，文件保存在接收电脑的：')).toHaveCount(0);
    receiver = startReceiver();
    const config = JSON.parse(fs.readFileSync(path.join(root, 'receiver', 'receiver.json'), 'utf8'));
    await expect.poll(async () => {
      try { return (await fetch(`${receiverBase}/local/status`, { headers: { Authorization: `Bearer ${config.admin_token}` } })).status; }
      catch { return 0; }
    }).toBe(200);
    await page.getByRole('button', { name: '确认正式交付' }).click();
    await expectSuccess(page);
  });

  test('快照被等长修改后拒绝交付，重试仍不能绕过哈希校验', async ({ page }) => {
    const snapshot = path.join(root, 'workspace', '.glx-review', 'snapshots', projectId, version.version.id, '恢复验证.bin');
    const changed = Buffer.from(content);
    changed[0] ^= 0xff;
    fs.writeFileSync(snapshot, changed);
    await openDelivery(page);
    await page.getByRole('button', { name: '确认正式交付' }).click();
    await expect(page.getByText(/交付失败：.*与审核通过时的内容不一致/)).toBeVisible();
    await expectNoSuccess();
    await page.getByRole('button', { name: '继续传输' }).click();
    await expect.poll(async () => (await lastDelivery()).status).toBe('failed');
    await expectNoSuccess();
    expect(ranges).toHaveLength(0);
    expect(fs.readdirSync(path.join(root, 'received'))).toHaveLength(0);
  });

  test('磁盘不足响应显示具体原因，恢复后重试成功且只保留同一条记录', async ({ page }) => {
    fault = 'storage';
    await openDelivery(page);
    await page.getByRole('button', { name: '确认正式交付' }).click();
    await expect(page.getByText(/交付失败：.*磁盘空间不足/)).toBeVisible();
    const before = await lastDelivery();
    await expectNoSuccess();
    fault = 'none';
    await page.getByRole('button', { name: '继续传输' }).click();
    await expectSuccess(page);
    expect((await lastDelivery()).id).toBe(before.id);
  });
});
