import { expect, test, type Page } from '@playwright/test';
import { readState } from './global-setup';

const state = readState();
const receiverBase = state.receiverUiBase;

function receiverFetch(pathname: string, init: RequestInit = {}, token?: string): Promise<Response> {
  return fetch(`${receiverBase}${pathname}`, {
    ...init,
    headers: {
      'Content-Type': 'application/json',
      ...(token ? { Authorization: `Bearer ${token}` } : {}),
      ...(init.headers ?? {}),
    },
  });
}

test.describe.serial('接收端界面', () => {
  let page: Page;
  let pairedToken = '';

  test.beforeAll(async ({ browser }) => {
    const context = await browser.newContext({ viewport: { width: 1024, height: 800 } });
    page = await context.newPage();
    await page.goto(state.receiverUiUrl);
    await expect(page.getByRole('heading', { name: '接收电脑' })).toBeVisible();
  });

  test('显示本机信息、保存位置与可用空间', async () => {
    await expect(page.getByText('这台电脑', { exact: true })).toBeVisible();
    await expect(page.getByText('还没有创作者电脑连接')).toBeVisible();
    await expect(page.getByText(state.receiverUiReceiveRoot)).toBeVisible();
    await expect(page.getByText(/可用空间/)).toBeVisible();
    await expect(page.getByText('还没有收到交付')).toBeVisible();
  });

  test('配对请求：可以拒绝', async () => {
    const requestId = `deny-${Date.now()}`;
    await receiverFetch('/v1/pair/request', {
      method: 'POST',
      body: JSON.stringify({
        request_id: requestId,
        creator_name: '被拒绝的创作者',
        server_id: 'deny-server',
      }),
    });

    await expect(page.getByText('被拒绝的创作者 请求连接这台电脑')).toBeVisible();
    await page.getByRole('button', { name: '拒绝' }).click();
    await expect(page.getByText('被拒绝的创作者 请求连接这台电脑')).toHaveCount(0);

    const status = await (await receiverFetch(`/v1/pair/status?request_id=${requestId}`)).json();
    expect(status.status).toBe('denied');
  });

  test('配对请求：允许后出现在已连接列表', async () => {
    const requestId = `allow-${Date.now()}`;
    await receiverFetch('/v1/pair/request', {
      method: 'POST',
      body: JSON.stringify({
        request_id: requestId,
        creator_name: '测试创作者电脑',
        server_id: 'allow-server',
      }),
    });

    await expect(page.getByText('测试创作者电脑 请求连接这台电脑')).toBeVisible();
    await page.getByRole('button', { name: '允许连接' }).click();
    await expect(page.getByText('已允许连接的创作者电脑')).toBeVisible();
    await expect(page.getByText('测试创作者电脑').first()).toBeVisible();

    const status = await (await receiverFetch(`/v1/pair/status?request_id=${requestId}`)).json();
    expect(status.status).toBe('approved');
    pairedToken = status.token as string;
    expect(pairedToken.length).toBeGreaterThan(10);
  });

  test('接收交付：界面显示进度与保存位置', async () => {
    const content = Buffer.from('接收端界面测试内容');
    const sha = (await import('node:crypto'))
      .createHash('sha256')
      .update(content)
      .digest('hex');

    const begin = await receiverFetch(
      '/v1/deliveries',
      {
        method: 'POST',
        body: JSON.stringify({
          delivery_id: `ui-${Date.now()}`,
          project_name: '界面项目',
          version_label: 'V01',
          total_bytes: content.length,
          files: [
            {
              file_id: 'f1',
              rel_path: '说明.txt',
              size: content.length,
              sha256: sha,
            },
          ],
        }),
      },
      pairedToken,
    );
    expect(begin.ok).toBe(true);
    const deliveryId = (await begin.json()).delivery_id as string;

    await expect(page.getByText('界面项目 V01')).toBeVisible();

    const upload = await receiverFetch(
      `/v1/deliveries/${deliveryId}/files/f1`,
      {
        method: 'PUT',
        headers: {
          'Content-Range': `bytes 0-${content.length - 1}/${content.length}`,
          'Content-Type': 'application/octet-stream',
        },
        body: content,
      },
      pairedToken,
    );
    expect(upload.ok).toBe(true);

    const commit = await receiverFetch(
      `/v1/deliveries/${deliveryId}/commit`,
      { method: 'POST' },
      pairedToken,
    );
    expect(commit.ok).toBe(true);

    await expect(page.getByText('已保存到：')).toBeVisible();
    await expect(page.getByText('已完成').first()).toBeVisible();
  });

  test('可以断开创作者电脑的连接', async () => {
    await page.getByRole('button', { name: '断开' }).click();
    await expect(page.getByText('还没有创作者电脑连接')).toBeVisible();

    const ping = await receiverFetch('/v1/ping', { method: 'POST' }, pairedToken);
    expect(ping.status).toBe(401);
  });

  test('修改设备名称后保存', async () => {
    const nameInput = page.getByRole('textbox').first();
    await nameInput.fill('会议室笔记本');
    await nameInput.blur();
    await expect(nameInput).toHaveValue('会议室笔记本');

    const snapshot = await (
      await receiverFetch('/local/status', {}, state.receiverUiAdminToken)
    ).json();
    expect(snapshot.name).toBe('会议室笔记本');
  });
});
