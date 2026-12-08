import fs from 'node:fs';
import { fileURLToPath } from 'node:url';
import path from 'node:path';
import { expect, test, type Page } from '@playwright/test';
import { readState } from './global-setup';

const state = readState();
const shotDir = path.resolve(
  path.dirname(fileURLToPath(import.meta.url)),
  '..',
  '..',
  'docs',
  'screenshots',
);

function shot(page: Page, name: string): Promise<Buffer> {
  fs.mkdirSync(shotDir, { recursive: true });
  return page.screenshot({ path: path.join(shotDir, `${name}.png`), fullPage: false });
}

test.describe.serial('完整用户流程：工作区 → 项目 → 提审 → 审核 → 交付', () => {
  let creator: Page;
  let reviewer: Page;
  let projectName = '春季新品';
  let brand = '星野';
  let pairingCode = '';

  test.beforeAll(async ({ browser }) => {
    const creatorContext = await browser.newContext({ viewport: { width: 1440, height: 900 } });
    creator = await creatorContext.newPage();
    const reviewerContext = await browser.newContext({
      viewport: { width: 390, height: 844 },
      isMobile: true,
      hasTouch: true,
      userAgent:
        'Mozilla/5.0 (iPhone; CPU iPhone OS 17_0 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/17.0 Mobile/15E148 Safari/604.1',
    });
    reviewer = await reviewerContext.newPage();
  });

  test('1. 创作者选择工作区并创建项目', async () => {
    await creator.goto(`${state.baseUrl}/creator?token=${state.adminToken}`);
    await expect(creator.getByText('还没有选择工作区').first()).toBeVisible();

    await creator.getByRole('button', { name: '工作区', exact: true }).click();
    await expect(creator.getByText('先选择一个工作区')).toBeVisible();
    await creator.getByRole('button', { name: '选择工作区文件夹' }).click();

    // 图形化选择器：从个人文件夹进入工作区目录
    const workspaceName = path.basename(state.workspace);
    await creator.locator('.modal .list-item', { hasText: workspaceName }).first().click();
    await creator.getByRole('button', { name: '选择当前文件夹' }).click();
    await expect(creator.getByText(workspaceName).first()).toBeVisible();

    await creator.getByRole('button', { name: '项目', exact: true }).click();
    await creator.getByPlaceholder('例如：星野').fill(brand);
    await creator.getByPlaceholder('例如：春季新品').fill(projectName);
    await expect(creator.getByText('项目将保存在：')).toBeVisible();
    await expect(creator.getByText(`${brand}_${projectName}`).first()).toBeVisible();

    await creator.getByRole('button', { name: '创建项目' }).click();
    await expect(creator.getByRole('heading', { name: projectName })).toBeVisible();
    await expect(creator.getByText('还没有提交审核').first()).toBeVisible();
    await shot(creator, '01-创作者-新建项目');
  });

  test('2. 手机通过配对码加入，创作者授权', async () => {
    await creator.getByRole('button', { name: '设备', exact: true }).click();
    pairingCode = (await creator.getByTestId('pairing-code').innerText()).trim();
    expect(pairingCode).toMatch(/^\d{6}$/);

    await reviewer.goto(`${state.baseUrl}/review`);
    await reviewer.getByPlaceholder('6 位数字').fill(pairingCode);
    await reviewer.getByPlaceholder('例如：我的手机').fill('我的手机');
    await reviewer.getByRole('button', { name: '加入审核' }).click();
    await expect(reviewer.getByText('等待创作者授权')).toBeVisible();

    // 未授权时看不到任何任务
    await expect(reviewer.getByTestId('task-card')).toHaveCount(0);

    await expect(creator.locator('.list-item', { hasText: '我的手机' })).toBeVisible();
    await creator.getByRole('button', { name: '授权为审核设备' }).click();

    await expect(reviewer.getByRole('heading', { name: '审核任务' })).toBeVisible();
    await expect(reviewer.getByText('还没有分配给你的审核任务')).toBeVisible();
  });

  test('3. 创作者选择内容并提交 V01', async () => {
    await creator.getByRole('button', { name: '项目', exact: true }).click();
    await creator.getByTestId('project-card').first().click();
    await creator.getByRole('button', { name: '选择文件或文件夹' }).click();

    const sourceName = path.basename(state.source);
    const entry = creator.locator('.modal .list-item', { hasText: sourceName }).first();
    await entry.getByRole('button', { name: '选择' }).click();
    await creator.getByRole('button', { name: /选择已选的 1 项/ }).click();

    await expect(creator.getByText('本次将提交 8 个文件')).toBeVisible();
    await expect(creator.getByText('宣传片.webm').first()).toBeVisible();
    await shot(creator, '03-创作者-提交审核');

    await creator.locator('.checkbox-row', { hasText: '我的手机' }).locator('input').check();
    await creator
      .getByPlaceholder('例如：第一版完整文案与海报，视频为初剪。')
      .fill('第一版：完整文案、海报与宣传片');
    await creator.getByRole('button', { name: /提交 V01 审核/ }).click();

    await expect(creator.getByText('V01（最新）')).toBeVisible();
    await expect(creator.getByRole('button', { name: /V01（最新）/ })).toBeVisible();

    await shot(creator, '04-创作者-版本与反馈');
    // 提审阶段文件不会进入接收电脑
    const received = fs.readdirSync(state.receiveRoot);
    expect(received).toHaveLength(0);
  });

  test('4. 审核端真正打开并播放文件，添加时间码评论', async () => {
    await expect(reviewer.getByText(projectName)).toBeVisible();
    await reviewer.getByTestId('task-card').first().click();
    await expect(reviewer.getByRole('heading', { name: projectName })).toBeVisible();

    // 视频：可以真正加载并播放
    await reviewer.locator('.list-item', { hasText: '宣传片.webm' }).click();
    const video = reviewer.locator('video');
    await expect(video).toBeVisible();
    await video.click();
    await reviewer.waitForFunction(() => {
      const element = document.querySelector('video') as HTMLVideoElement | null;
      return !!element && element.readyState >= 2 && element.duration > 0;
    });
    const before = await video.evaluate((element: HTMLVideoElement) => element.currentTime);
    await video.evaluate((element: HTMLVideoElement) => element.play());
    await reviewer.waitForTimeout(900);
    const after = await video.evaluate((element: HTMLVideoElement) => element.currentTime);
    expect(after).toBeGreaterThan(before);

    await shot(reviewer, '05-审核端-视频预览');
    // 时间码评论
    await video.evaluate((element: HTMLVideoElement) => {
      element.pause();
      element.currentTime = 1;
    });
    await reviewer.getByRole('button', { name: '在当前时间点评论' }).click();
    await reviewer.getByPlaceholder('写下你的意见…').fill('这里画面需要更亮一些');
    await reviewer.getByRole('button', { name: '发送' }).click();
    await expect(reviewer.getByText('这里画面需要更亮一些')).toBeVisible();
    await expect(reviewer.getByRole('button', { name: /00:01/ })).toBeVisible();

    // 点击评论上的时间码可以跳回对应位置
    await video.evaluate((element: HTMLVideoElement) => {
      element.currentTime = 0;
    });
    await reviewer.getByRole('button', { name: /00:01/ }).click();
    const jumped = await video.evaluate((element: HTMLVideoElement) => element.currentTime);
    expect(jumped).toBeGreaterThan(0.5);

    // 图片
    await reviewer.locator('.list-item', { hasText: '海报.png' }).click();
    await reviewer.waitForFunction(() => {
      const image = document.querySelector('.preview-image') as HTMLImageElement | null;
      return !!image && image.complete && image.naturalWidth > 0;
    });

    // 音频
    await reviewer.locator('.list-item', { hasText: '配乐.wav' }).click();
    await reviewer.waitForFunction(() => {
      const audio = document.querySelector('audio') as HTMLAudioElement | null;
      return !!audio && audio.readyState >= 1 && audio.duration > 0;
    });

    // PDF
    const pdfResponse = reviewer.waitForResponse(
      (response) => response.url().includes('/api/files/') && response.url().includes('content'),
    );
    await reviewer.locator('.list-item', { hasText: '方案.pdf' }).click();
    const response = await pdfResponse;
    expect(response.status()).toBe(200);
    await expect(reviewer.locator('iframe.preview-pdf')).toBeVisible();

    // 文本与表格
    await reviewer.locator('.list-item', { hasText: '文案.txt' }).click();
    await expect(reviewer.locator('.preview-text')).toContainText('第一版文案');
    await reviewer.locator('.list-item', { hasText: '数据.csv' }).click();
    await expect(reviewer.locator('.preview-table')).toContainText('线上');

    // 无法预览的文件：显示信息，且没有下载权限时不能下载
    await reviewer.locator('.list-item', { hasText: '设计稿.psd' }).click();
    await expect(reviewer.getByText('无法直接在浏览器里预览')).toBeVisible();
    await expect(reviewer.getByText('创作者没有为这台设备开启下载权限')).toBeVisible();

    await shot(reviewer, '06-审核端-无法预览的文件');
    // 标记需要修改
    await reviewer.locator('.list-item', { hasText: '宣传片.webm' }).click();
    await reviewer.getByRole('button', { name: '需要修改', exact: true }).click();
    await expect(reviewer.locator('.card', { hasText: '宣传片.webm' }).getByText('需要修改').first()).toBeVisible();
  });

  test('5. 创作者看到反馈，修改后提交 V02', async () => {
    await creator.getByRole('button', { name: '版本与反馈' }).click();
    await expect(creator.getByRole('button', { name: /V01（最新）/ })).toBeVisible();
    await creator.locator('.list-item', { hasText: '宣传片.webm' }).first().click();
    await expect(creator.getByText('这里画面需要更亮一些')).toBeVisible();
    await expect(creator.getByRole('button', { name: /00:01/ })).toBeVisible();

    // 修改工作文件后重新提审
    fs.writeFileSync(
      path.join(state.source, '文案.txt'),
      '第二版文案：春风十里，不如新品上市（已按意见修改）。',
      'utf-8',
    );

    await creator.getByRole('button', { name: '提交审核', exact: true }).click();
    await creator.getByRole('button', { name: '选择文件或文件夹' }).click();
    const sourceName = path.basename(state.source);
    await creator.locator('.modal .list-item', { hasText: sourceName }).first().click();
    await creator.getByRole('button', { name: /选择已选的 1 项/ }).click();
    await expect(creator.getByText('本次将提交 8 个文件')).toBeVisible();
    await creator.locator('.checkbox-row', { hasText: '我的手机' }).locator('input').check();
    await creator.getByPlaceholder('例如：第一版完整文案与海报，视频为初剪。').fill('第二版：已按意见修改');
    await creator.getByRole('button', { name: /提交 V02 审核/ }).click();

    await expect(creator.getByRole('button', { name: /V02（最新）/ })).toBeVisible();
    await expect(creator.getByRole('button', { name: /V01（历史）/ })).toBeVisible();
  });

  test('6. 审核端区分当前版本与历史版本，并审核通过 V02', async () => {
    await reviewer.getByRole('button', { name: '返回任务' }).click();
    await expect(reviewer.locator('.card', { hasText: 'V02' }).first()).toBeVisible();
    await reviewer.getByTestId('task-card').filter({ hasText: 'V02' }).first().click();

    await expect(reviewer.getByText('当前版本')).toBeVisible();
    await reviewer.locator('.list-item', { hasText: '文案.txt' }).click();
    await expect(reviewer.locator('.preview-text')).toContainText('第二版文案');

    // 历史版本与旧评论仍然保留
    await reviewer.getByRole('button', { name: /V01（历史）/ }).click();
    await expect(reviewer.getByText('历史版本')).toBeVisible();
    await reviewer.locator('.list-item', { hasText: '宣传片.webm' }).click();
    await expect(reviewer.getByText('这里画面需要更亮一些')).toBeVisible();

    await reviewer.getByRole('button', { name: /V02（当前）/ }).click();
    await shot(reviewer, '08-审核端-历史版本与评论');
    await reviewer.getByRole('button', { name: '全部通过', exact: true }).click();
    await expect(reviewer.getByText('审核通过').first()).toBeVisible();
  });

  test('7. 开启下载权限后审核端可以下载无法预览的文件', async () => {
    await creator.getByRole('button', { name: '设备', exact: true }).click();
    await creator.getByRole('button', { name: '开启下载权限' }).click();
    await expect(creator.getByRole('button', { name: '关闭下载权限' })).toBeVisible();

    // 权限变化会通过事件实时推送到审核端，无需手动刷新
    await reviewer.getByRole('button', { name: /V02（当前）/ }).click();
    await reviewer.locator('.list-item', { hasText: '设计稿.psd' }).click();
    await expect(reviewer.getByRole('button', { name: '下载到本机' })).toBeVisible();
  });

  test('8. 连接接收电脑并正式交付被批准的版本', async () => {
    await creator.getByRole('button', { name: '设备', exact: true }).click();
    await creator.getByRole('button', { name: '查找接收电脑' }).click();
    await expect(creator.locator('.list-item', { hasText: '请求连接' }).first()).toBeVisible();
    await creator.getByRole('button', { name: '请求连接' }).first().click();
    await expect(creator.getByText('已连接的接收电脑（1）')).toBeVisible();

    await creator.getByRole('button', { name: '项目', exact: true }).click();
    await creator.getByTestId('project-card').first().click();
    await creator.getByRole('button', { name: '正式交付', exact: true }).click();

    await expect(creator.getByRole('button', { name: 'V02' }).first()).toBeVisible();
    await expect(creator.getByRole('button', { name: 'V01' })).toHaveCount(0);
    await creator.getByRole('button', { name: '确认正式交付' }).click();

    const successNotice = creator.locator('.notice-mint', { hasText: '交付成功' }).first();
    await expect(successNotice).toBeVisible({ timeout: 60_000 });
    const targetText = await successNotice.innerText();
    expect(targetText).toContain('V02');

    await shot(creator, '07-创作者-正式交付成功');
    // 接收电脑上的文件与被批准的版本一致（路径以界面显示的保存位置为准）
    const deliveredDir = targetText.split('：').pop()?.trim() ?? '';
    expect(deliveredDir.startsWith(state.receiveRoot)).toBe(true);
    const deliveredText = fs.readFileSync(
      path.join(deliveredDir, path.basename(state.source), '文案.txt'),
      'utf-8',
    );
    expect(deliveredText).toContain('第二版文案');
    expect(fs.existsSync(path.join(deliveredDir, '交付清单.json'))).toBe(true);
    // 未审核通过的版本不会被交付
    expect(fs.existsSync(path.join(path.dirname(deliveredDir), 'V01'))).toBe(false);

    // 接收端同样显示交付结果
    const receiverResponse = await fetch(
      `http://127.0.0.1:18802/local/status`,
      { headers: { Authorization: `Bearer ${state.receiverAdminToken}` } },
    );
    const snapshot = (await receiverResponse.json()) as {
      deliveries: Array<{ status: string; version_label: string }>;
    };
    expect(snapshot.deliveries[0].status).toBe('completed');
    expect(snapshot.deliveries[0].version_label).toBe('V02');
  });

  test('9. 取消授权后审核端立即失去访问', async () => {
    await creator.getByRole('button', { name: '设备', exact: true }).click();
    await creator.getByRole('button', { name: '取消授权' }).first().click();

    await expect(reviewer.getByText('授权已取消')).toBeVisible();
    await expect(reviewer.getByTestId('task-card')).toHaveCount(0);

    // 凭证失效后接口也不再返回数据
    const response = await fetch(`${state.baseUrl}/api/review/tasks`, {
      headers: { Authorization: `Bearer ${await reviewer.evaluate(() => window.localStorage.getItem('glx.review.token') ?? '')}` },
    });
    expect(response.status).toBe(403);
  });


});
