import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { expect, test, type Page } from '@playwright/test';
import { readState } from './global-setup';

const state = readState();
const projectRoot = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..', '..');
const workspace = path.join(path.dirname(state.workspace), `glx-ui-workspace-${Date.now()}`);
const projectName = '界面检查项目';

async function api(pathname: string, init: RequestInit = {}): Promise<Response> {
  return fetch(`${state.baseUrl}${pathname}`, {
    ...init,
    headers: {
      Authorization: `Bearer ${state.adminToken}`,
      'Content-Type': 'application/json',
      ...(init.headers ?? {}),
    },
  });
}

/** 大量连接处于 TIME_WAIT 时本机可能临时分配不到端口，这里做几次重试。 */
async function retry<T>(run: () => Promise<T>, attempts = 5): Promise<T> {
  let lastError: unknown;
  for (let index = 0; index < attempts; index += 1) {
    try {
      return await run();
    } catch (error) {
      lastError = error;
      await new Promise((resolve) => setTimeout(resolve, 500 * (index + 1)));
    }
  }
  throw lastError;
}

async function computed(page: Page, property: string, selector: string): Promise<string> {
  return page
    .locator(selector)
    .first()
    .evaluate((element, prop) => getComputedStyle(element).getPropertyValue(prop), property);
}

test.describe.serial('界面元素、动效与状态', () => {
  let creator: Page;

  const goProjects = async () => {
    await creator.getByTestId('nav-projects').click();
    await expect(creator.getByText('新建项目')).toBeVisible();
  };

  const goDevices = async () => {
    await creator.getByTestId('nav-devices').click();
    await expect(creator.getByTestId('pairing-code')).toBeVisible();
  };

  test.beforeAll(async ({ browser }) => {
    fs.mkdirSync(workspace, { recursive: true });
    const response = await retry(() =>
      api('/api/admin/workspace', {
        method: 'POST',
        body: JSON.stringify({ path: workspace }),
      }),
    );
    expect(response.ok).toBe(true);
    const context = await browser.newContext({ viewport: { width: 1440, height: 900 } });
    creator = await context.newPage();
    await creator.goto(`${state.baseUrl}/creator?token=${state.adminToken}`);
    await goProjects();
  });

  test('设计变量：圆角、配色、阴影与字体符合柔和界面风', async () => {
    expect(await computed(creator, 'background-color', 'body')).toBe('rgb(241, 245, 249)');
    expect(await computed(creator, 'color', 'body')).toBe('rgb(31, 41, 55)');
    expect(await computed(creator, 'font-family', 'body')).toContain('Inter');

    const card = creator.locator('.card').first();
    expect(await card.evaluate((el) => getComputedStyle(el).borderRadius)).toBe('24px');
    expect(await card.evaluate((el) => getComputedStyle(el).backgroundColor)).toBe(
      'rgb(255, 255, 255)',
    );
    expect(await card.evaluate((el) => getComputedStyle(el).boxShadow)).toContain(
      'rgba(148, 163, 184, 0.25)',
    );

    const input = creator.getByPlaceholder('例如：星野');
    expect(await input.evaluate((el) => getComputedStyle(el).borderRadius)).toBe('16px');
    expect(await input.evaluate((el) => getComputedStyle(el).backgroundColor)).toBe(
      'rgb(241, 245, 249)',
    );
    expect(await input.evaluate((el) => getComputedStyle(el).borderTopWidth)).toBe('0px');

    const bigChip = creator.locator('.chip-lg').first();
    expect(await bigChip.evaluate((el) => getComputedStyle(el).borderRadius)).toBe('16px');
    expect(await bigChip.evaluate((el) => getComputedStyle(el).width)).toBe('56px');
  });

  test('按钮：禁用态、悬停上浮、按下回落内凹', async () => {
    await goProjects();
    const button = creator.getByRole('button', { name: '创建项目' });
    await expect(button).toBeDisabled();

    await creator.getByPlaceholder('例如：春季新品').fill('待创建项目');
    await expect(button).toBeEnabled();
    await creator.mouse.move(5, 5);
    await expect
      .poll(() => button.evaluate((el) => getComputedStyle(el).backgroundColor))
      .toBe('rgb(99, 102, 241)');
    expect(await button.evaluate((el) => getComputedStyle(el).borderRadius)).toBe('16px');
    await expect
      .poll(() => button.evaluate((el) => getComputedStyle(el).boxShadow))
      .toContain('rgba(99, 102, 241, 0.25)');

    // 小号按钮同样不得小于 16px 圆角
    const smallButton = creator.getByTestId('nav-projects');
    expect(await smallButton.evaluate((el) => getComputedStyle(el).borderRadius)).toBe('16px');

    await button.hover();
    await expect
      .poll(() => button.evaluate((el) => getComputedStyle(el).transform))
      .toContain('-4');

    await creator.mouse.down();
    await expect
      .poll(() => button.evaluate((el) => getComputedStyle(el).transform))
      .toContain('0.96');
    // 松开前把鼠标移开，避免真的触发创建
    await creator.mouse.move(5, 5);
    await creator.mouse.up();
    await creator.getByPlaceholder('例如：春季新品').fill('');
  });

  test('输入框：聚焦时变白并出现柔光外环', async () => {
    await goProjects();
    const input = creator.getByPlaceholder('例如：星野');
    await input.focus();
    await expect
      .poll(() => input.evaluate((el) => getComputedStyle(el).backgroundColor))
      .toBe('rgb(255, 255, 255)');
    const shadow = await input.evaluate((el) => getComputedStyle(el).boxShadow);
    expect(shadow).toContain('rgba(99, 102, 241, 0.2)');
  });

  test('卡片：悬停上浮、阴影转为靛蓝，并出现成功提示', async () => {
    await goProjects();
    await creator.getByPlaceholder('例如：星野').fill('星野');
    await creator.getByPlaceholder('例如：春季新品').fill(projectName);
    await creator.getByRole('button', { name: '创建项目' }).click();
    await expect(creator.getByText(`项目「${projectName}」已就绪`)).toBeVisible();

    await goProjects();
    const card = creator.getByTestId('project-card').first();
    await expect(card).toBeVisible();
    await card.hover();
    await expect
      .poll(() => card.evaluate((el) => getComputedStyle(el).transform))
      .toContain('-8');
    await expect
      .poll(() => card.evaluate((el) => getComputedStyle(el).boxShadow))
      .toContain('rgba(99, 102, 241, 0.2)');
  });

  test('提示条出现后自动消失', async () => {
    await expect(creator.getByText(`项目「${projectName}」已就绪`)).toBeHidden({ timeout: 9000 });
  });

  test('同名项目：给出明确选择而不是静默覆盖', async () => {
    await goProjects();
    await creator.getByPlaceholder('例如：星野').fill('星野');
    await creator.getByPlaceholder('例如：春季新品').fill(projectName);
    await creator.getByRole('button', { name: '创建项目' }).click();

    await expect(creator.getByText('已经有一个同名文件夹')).toBeVisible();
    await expect(creator.getByRole('button', { name: '使用这个已有项目' })).toBeVisible();
    await creator.getByRole('button', { name: '返回修改名称' }).click();
    await expect(creator.getByText('已经有一个同名文件夹')).toHaveCount(0);
  });

  test('模态框：Esc 与点击遮罩都可以关闭', async () => {
    await creator.getByTestId('nav-workspace').click();
    await creator.getByRole('button', { name: '更换工作区' }).click();
    const modal = creator.locator('.modal');
    await expect(modal).toBeVisible();

    await creator.keyboard.press('Escape');
    await expect(modal).toHaveCount(0);

    await creator.getByRole('button', { name: '更换工作区' }).click();
    await expect(modal).toBeVisible();
    await creator.locator('.modal-backdrop').click({ position: { x: 5, y: 5 } });
    await expect(modal).toHaveCount(0);
  });

  test('键盘可达：Tab 聚焦导航按钮，回车触发', async () => {
    await goProjects();
    await creator.locator('body').click({ position: { x: 2, y: 2 } });
    await creator.keyboard.press('Tab');
    await creator.keyboard.press('Tab');
    await creator.keyboard.press('Tab');
    const focused = await creator.evaluate(() => document.activeElement?.textContent ?? '');
    expect(focused).toContain('工作区');
    await creator.keyboard.press('Enter');
    await expect(creator.getByText('工作区是保存所有项目')).toBeVisible();
  });

  test('加载态：查找接收电脑时按钮显示旋转指示', async () => {
    await goDevices();
    const scanButton = creator.getByRole('button', { name: '查找接收电脑' });
    await scanButton.click();
    const spinner = scanButton.locator('.spinner');
    await expect(spinner).toBeVisible();
    expect(await spinner.evaluate((el) => getComputedStyle(el).animationName)).toBe('spin');
    await expect(creator.getByText('已连接的接收电脑（0）')).toBeVisible();
  });

  test('空状态与引导：设备页给出明确下一步', async () => {
    await goDevices();
    await expect(creator.getByText('还没有设备等待授权')).toBeVisible();
    await expect(creator.getByText('还没有授权任何审核设备')).toBeVisible();
    await expect(creator.getByText('还没有连接接收电脑')).toBeVisible();
  });

  test('设备列表图标块：40px 圆形、靛蓝 10% 底', async () => {
    const status = await (await retry(() => api('/api/admin/status'))).json();
    const join = await retry(() =>
      fetch(`${state.baseUrl}/api/review/join`, {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({
          code: status.pairing.code,
          device_name: '界面检查手机',
          platform: 'iOS',
        }),
      }),
    );
    expect(join.ok).toBe(true);

    await goDevices();
    const chip = creator
      .locator('.list-item', { hasText: '界面检查手机' })
      .locator('.chip')
      .first();
    await expect(chip).toBeVisible();
    expect(await chip.evaluate((el) => getComputedStyle(el).width)).toBe('40px');
    expect(await chip.evaluate((el) => getComputedStyle(el).borderRadius)).toBe('999px');
    expect(await chip.evaluate((el) => getComputedStyle(el).backgroundColor)).toBe(
      'rgba(99, 102, 241, 0.1)',
    );
    expect(await chip.evaluate((el) => getComputedStyle(el).color)).toBe('rgb(99, 102, 241)');
  });

  test('减少动态效果：关闭位移与过渡时长', async ({ browser }) => {
    // 该用例可以单独运行：确保工作区里至少有一个项目卡片
    const projects = await (await retry(() => api('/api/projects'))).json();
    if (projects.length === 0) {
      await retry(() =>
        api('/api/projects', {
          method: 'POST',
          body: JSON.stringify({
            project_date: '2026-12-08',
            brand: '星野',
            name: `${projectName}-动效`,
          }),
        }),
      );
    }

    const context = await browser.newContext({
      viewport: { width: 1440, height: 900 },
      reducedMotion: 'reduce',
    });
    const page = await context.newPage();
    await page.goto(`${state.baseUrl}/creator?token=${state.adminToken}`);
    await page.getByTestId('nav-projects').click();

    const card = page.getByTestId('project-card').first();
    await card.hover();
    await page.waitForTimeout(200);
    expect(await card.evaluate((el) => getComputedStyle(el).transform)).toBe('none');
    const duration = await card.evaluate((el) => getComputedStyle(el).transitionDuration);
    expect(['0.01ms', '1e-05s']).toContain(duration);
    await context.close();
  });

  test('进度条使用宽度过渡（交付时可以看到状态变化）', async () => {
    const assets = path.join(projectRoot, 'web', 'dist', 'creator', 'assets');
    const files = fs.readdirSync(assets).filter((name) => name.endsWith('.css'));
    expect(files.length).toBeGreaterThan(0);
    const css = fs.readFileSync(path.join(assets, files[0]), 'utf-8');
    expect(css).toContain('.progress-bar');
    expect(css).toMatch(/\.progress-bar[^}]*transition:\s*width/);
  });
});
