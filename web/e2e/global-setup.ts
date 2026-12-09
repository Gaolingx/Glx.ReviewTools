import { execSync, spawn, type ChildProcess } from 'node:child_process';
import http from 'node:http';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { chromium } from '@playwright/test';

export const SERVER_PORT = 18801;
export const RECEIVER_PORT = 18802;
export const RECEIVER_UI_PORT = 18804;

export interface E2EState {
  receiverUiUrl: string;
  receiverUiBase: string;
  receiverUiAdminToken: string;
  receiverUiReceiveRoot: string;
  receiverUiData: string;
  receiverUiPid: number;
  serverData: string;
  receiverData: string;
  baseUrl: string;
  adminToken: string;
  receiverAdminToken: string;
  workspace: string;
  source: string;
  receiveRoot: string;
  serverPid: number;
  receiverPid: number;
}

const currentDir = path.dirname(fileURLToPath(import.meta.url));

export const statePath = path.resolve(currentDir, '.e2e-state.json');
export const projectRoot = path.resolve(currentDir, '..', '..');

function binary(name: string): string {
  const suffix = process.platform === 'win32' ? '.exe' : '';
  return path.join(projectRoot, 'target', 'debug', `${name}${suffix}`);
}

export function readState(): E2EState {
  return JSON.parse(fs.readFileSync(statePath, 'utf-8')) as E2EState;
}

export async function waitForHealth(
  url: string,
  timeoutMs = 30_000,
  expectedStatus = 200,
): Promise<void> {
  const deadline = Date.now() + timeoutMs;
  while (Date.now() < deadline) {
    try {
      const response = await fetch(url, { signal: AbortSignal.timeout(1000) });
      if (response.status === expectedStatus) return;
    } catch {
      /* 还没启动 */
    }
    await new Promise((resolve) => setTimeout(resolve, 250));
  }
  throw new Error(`等待服务启动超时：${url}`);
}

/** 接收端界面在桌面外壳里运行；测试时用一个极简静态服务把同一份构建产物提供给浏览器。 */
function startStaticServer(root: string, port: number): Promise<http.Server> {
  const types: Record<string, string> = {
    '.html': 'text/html; charset=utf-8',
    '.js': 'text/javascript; charset=utf-8',
    '.css': 'text/css; charset=utf-8',
    '.svg': 'image/svg+xml',
  };
  const server = http.createServer((request, response) => {
    const urlPath = decodeURIComponent((request.url ?? '/').split('?')[0]);
    const file = path.join(root, urlPath === '/' ? 'index.html' : urlPath.replace(/^\/+/, ''));
    if (!file.startsWith(root) || !fs.existsSync(file) || fs.statSync(file).isDirectory()) {
      response.writeHead(404);
      response.end('not found');
      return;
    }
    response.writeHead(200, {
      'Content-Type': types[path.extname(file)] ?? 'application/octet-stream',
    });
    fs.createReadStream(file).pipe(response);
  });
  return new Promise((resolve) => server.listen(port, '127.0.0.1', () => resolve(server)));
}

function startProcess(command: string, args: string[]): ChildProcess {
  const child = spawn(command, args, { stdio: 'ignore', windowsHide: true });
  child.unref();
  return child;
}

/** 用浏览器生成真实可播放的测试素材（图片 / 视频 / 音频 / PDF / 文本）。 */
async function generateFixtures(sourceDir: string): Promise<void> {
  fs.mkdirSync(path.join(sourceDir, '素材'), { recursive: true });
  fs.writeFileSync(path.join(sourceDir, '文案.txt'), '第一版文案：春风十里，不如新品上市。', 'utf-8');
  fs.writeFileSync(
    path.join(sourceDir, '数据.csv'),
    '渠道,预算,负责人\n线上,12000,小王\n线下,8000,小李\n',
    'utf-8',
  );
  fs.writeFileSync(path.join(sourceDir, '素材', '细节图.png'), Buffer.from('placeholder', 'utf-8'));
  fs.writeFileSync(path.join(sourceDir, '设计稿.psd'), Buffer.from('fake-psd-content', 'utf-8'));

  // 最小可用的 PDF
  const pdf = `%PDF-1.4
1 0 obj << /Type /Catalog /Pages 2 0 R >> endobj
2 0 obj << /Type /Pages /Kids [3 0 R] /Count 1 >> endobj
3 0 obj << /Type /Page /Parent 2 0 R /MediaBox [0 0 300 200] /Contents 4 0 R /Resources << /Font << /F1 5 0 R >> >> >> endobj
4 0 obj << /Length 60 >> stream
BT /F1 18 Tf 40 120 Td (Review PDF) Tj ET
endstream endobj
5 0 obj << /Type /Font /Subtype /Type1 /BaseFont /Helvetica >> endobj
trailer << /Root 1 0 R >>
%%EOF`;
  fs.writeFileSync(path.join(sourceDir, '方案.pdf'), pdf, 'utf-8');

  // 16 位单声道 WAV（1 秒 440Hz）
  const sampleRate = 8000;
  const samples = sampleRate;
  const data = Buffer.alloc(samples * 2);
  for (let i = 0; i < samples; i += 1) {
    data.writeInt16LE(Math.round(Math.sin((i / sampleRate) * Math.PI * 2 * 440) * 12000), i * 2);
  }
  const header = Buffer.alloc(44);
  header.write('RIFF', 0);
  header.writeUInt32LE(36 + data.length, 4);
  header.write('WAVEfmt ', 8);
  header.writeUInt32LE(16, 16);
  header.writeUInt16LE(1, 20);
  header.writeUInt16LE(1, 22);
  header.writeUInt32LE(sampleRate, 24);
  header.writeUInt32LE(sampleRate * 2, 28);
  header.writeUInt16LE(2, 32);
  header.writeUInt16LE(16, 34);
  header.write('data', 36);
  header.writeUInt32LE(data.length, 40);
  fs.writeFileSync(path.join(sourceDir, '配乐.wav'), Buffer.concat([header, data]));

  const browser = await chromium.launch();
  const page = await browser.newPage();
  const media = await page.evaluate(async () => {
    const canvas = document.createElement('canvas');
    canvas.width = 320;
    canvas.height = 180;
    const context = canvas.getContext('2d')!;
    context.fillStyle = '#6366f1';
    context.fillRect(0, 0, 320, 180);
    context.fillStyle = '#ffffff';
    context.font = '28px sans-serif';
    context.fillText('海报 V01', 80, 100);
    const poster = canvas.toDataURL('image/png');

    const stream = canvas.captureStream(25);
    const recorder = new MediaRecorder(stream, { mimeType: 'video/webm;codecs=vp8' });
    const chunks: BlobPart[] = [];
    recorder.ondataavailable = (event) => chunks.push(event.data);
    recorder.start();
    let frame = 0;
    const timer = window.setInterval(() => {
      frame += 1;
      context.fillStyle = '#6366f1';
      context.fillRect(0, 0, 320, 180);
      context.fillStyle = '#ffffff';
      context.fillText(`宣传片 ${frame}`, 80, 100);
    }, 40);
    await new Promise((resolve) => setTimeout(resolve, 2000));
    window.clearInterval(timer);
    await new Promise<void>((resolve) => {
      recorder.onstop = () => resolve();
      recorder.stop();
    });
    const blob = new Blob(chunks, { type: 'video/webm' });
    const buffer = await blob.arrayBuffer();
    const bytes = new Uint8Array(buffer);
    let binary = '';
    for (const byte of bytes) binary += String.fromCharCode(byte);
    return { poster, video: btoa(binary) };
  });
  await browser.close();

  fs.writeFileSync(
    path.join(sourceDir, '海报.png'),
    Buffer.from(media.poster.replace(/^data:image\/png;base64,/, ''), 'base64'),
  );
  fs.writeFileSync(path.join(sourceDir, '宣传片.webm'), Buffer.from(media.video, 'base64'));
}

/**
 * 连续多次运行测试会留下大量 TIME_WAIT 连接，可能耗尽本机临时端口。
 * 启动前先等端口池恢复，避免出现难以理解的 EADDRINUSE 失败。
 */
async function waitForPortHeadroom(limit = 8000, attempts = 24): Promise<void> {
  const newline = String.fromCharCode(10);
  const count = (): number => {
    try {
      const command = process.platform === 'win32' ? 'netstat -ano' : 'netstat -an';
      const output = execSync(command, { encoding: 'utf-8', maxBuffer: 64 * 1024 * 1024 });
      return output.split(newline).filter((line) => line.includes('TIME_WAIT')).length;
    } catch {
      return 0;
    }
  };
  for (let index = 0; index < attempts; index += 1) {
    if (count() < limit) return;
    await new Promise((resolve) => setTimeout(resolve, 5000));
  }
}

export default async function globalSetup(): Promise<void> {
  await waitForPortHeadroom();
  const stamp = Date.now();
  const home = os.homedir();
  const workspace = path.join(home, `glx-e2e-workspace-${stamp}`);
  const source = path.join(home, `glx-e2e-source-${stamp}`);
  const receiveRoot = path.join(home, `glx-e2e-received-${stamp}`);
  const serverData = path.join(os.tmpdir(), `glx-e2e-server-${stamp}`);
  const receiverData = path.join(os.tmpdir(), `glx-e2e-receiver-${stamp}`);
  const receiverUiData = path.join(os.tmpdir(), `glx-e2e-receiver-ui-${stamp}`);
  const receiverUiReceiveRoot = path.join(home, `glx-e2e-received-ui-${stamp}`);

  fs.mkdirSync(workspace, { recursive: true });
  fs.mkdirSync(receiveRoot, { recursive: true });
  fs.mkdirSync(serverData, { recursive: true });
  fs.mkdirSync(receiverData, { recursive: true });
  fs.mkdirSync(receiverUiData, { recursive: true });
  fs.mkdirSync(receiverUiReceiveRoot, { recursive: true });
  await generateFixtures(source);

  const server = startProcess(binary('review-server'), [
    '--port',
    String(SERVER_PORT),
    '--data-dir',
    serverData,
  ]);
  const receiver = startProcess(binary('receiver-service'), [
    '--port',
    String(RECEIVER_PORT),
    '--data-dir',
    receiverData,
    '--receive-root',
    receiveRoot,
    '--auto-approve',
  ]);

  // 第二个接收端实例不自动批准配对，用于验证接收端界面的人工确认流程。
  const receiverUiProcess = startProcess(binary('receiver-service'), [
    '--port',
    String(RECEIVER_UI_PORT),
    '--data-dir',
    receiverUiData,
    '--receive-root',
    receiverUiReceiveRoot,
  ]);

  await Promise.all([
    waitForHealth(`http://127.0.0.1:${SERVER_PORT}/api/health`),
    // /local/status 需要凭证，401 表示接收端已经就绪；两个实例都必须启动成功。
    waitForHealth(`http://127.0.0.1:${RECEIVER_PORT}/local/status`, 30_000, 401),
    waitForHealth(`http://127.0.0.1:${RECEIVER_UI_PORT}/local/status`, 30_000, 401),
  ]);

  async function readConfig(directory: string, name: string): Promise<{ admin_token: string }> {
    const file = path.join(directory, name);
    const deadline = Date.now() + 10_000;
    while (Date.now() < deadline) {
      try {
        const config = JSON.parse(fs.readFileSync(file, 'utf-8')) as { admin_token?: string };
        if (config.admin_token) return config as { admin_token: string };
      } catch {
        // The service may still be writing its startup configuration.
      }
      await new Promise((resolve) => setTimeout(resolve, 100));
    }
    throw new Error(`等待服务配置文件就绪超时：${file}`);
  }

  const [serverConfig, receiverConfig, receiverUiConfig] = await Promise.all([
    readConfig(serverData, 'server.json'),
    readConfig(receiverData, 'receiver.json'),
    readConfig(receiverUiData, 'receiver.json'),
  ]);

  const tokenCheck = await fetch(`http://127.0.0.1:${SERVER_PORT}/api/admin/status`, {
    headers: { Authorization: `Bearer ${serverConfig.admin_token}` },
  });
  if (!tokenCheck.ok) {
    throw new Error(
      `端口 ${SERVER_PORT} 上已经有别的服务在运行，请先关闭它再执行测试。`,
    );
  }

  const receiverUi = await startStaticServer(
    path.join(projectRoot, 'web', 'dist', 'receiver'),
    0,
  );
  const receiverUiPort = (receiverUi.address() as import('node:net').AddressInfo).port;
  (globalThis as { __glxStaticServer?: http.Server }).__glxStaticServer = receiverUi;

  const state: E2EState = {
    receiverUiUrl: `http://127.0.0.1:${receiverUiPort}/?base=http://127.0.0.1:${RECEIVER_UI_PORT}&token=${receiverUiConfig.admin_token}`,
    receiverUiBase: `http://127.0.0.1:${RECEIVER_UI_PORT}`,
    receiverUiAdminToken: receiverUiConfig.admin_token,
    receiverUiReceiveRoot,
    receiverUiData,
    receiverUiPid: receiverUiProcess.pid ?? 0,
    serverData,
    receiverData,
    baseUrl: `http://127.0.0.1:${SERVER_PORT}`,
    adminToken: serverConfig.admin_token,
    receiverAdminToken: receiverConfig.admin_token,
    workspace,
    source,
    receiveRoot,
    serverPid: server.pid ?? 0,
    receiverPid: receiver.pid ?? 0,
  };
  fs.writeFileSync(statePath, JSON.stringify(state, null, 2));
}
