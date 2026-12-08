export class ApiError extends Error {
  code: string;
  detail: unknown;
  status: number;

  constructor(message: string, code: string, status: number, detail?: unknown) {
    super(message);
    this.name = 'ApiError';
    this.code = code;
    this.status = status;
    this.detail = detail;
  }
}

export class ApiClient {
  baseUrl: string;
  token: string | null;

  constructor(baseUrl: string, token: string | null) {
    this.baseUrl = baseUrl.replace(/\/$/, '');
    this.token = token;
  }

  async request<T>(path: string, init: RequestInit = {}): Promise<T> {
    const headers = new Headers(init.headers ?? {});
    if (this.token) {
      headers.set('Authorization', `Bearer ${this.token}`);
    }
    if (init.body && !headers.has('Content-Type')) {
      headers.set('Content-Type', 'application/json');
    }
    const response = await fetch(`${this.baseUrl}${path}`, { ...init, headers });
    const text = await response.text();
    const data = text ? safeJson(text) : null;
    if (!response.ok) {
      const error = (data as { error?: { code?: string; message?: string; detail?: unknown } })?.error;
      throw new ApiError(
        error?.message ?? `请求失败（${response.status}）`,
        error?.code ?? 'http_error',
        response.status,
        error?.detail,
      );
    }
    return data as T;
  }

  get<T>(path: string): Promise<T> {
    return this.request<T>(path, { method: 'GET' });
  }

  post<T>(path: string, body?: unknown): Promise<T> {
    return this.request<T>(path, {
      method: 'POST',
      body: body === undefined ? undefined : JSON.stringify(body),
    });
  }

  patch<T>(path: string, body?: unknown): Promise<T> {
    return this.request<T>(path, {
      method: 'PATCH',
      body: body === undefined ? undefined : JSON.stringify(body),
    });
  }

  fileUrl(fileId: string, download = false): string {
    const params = new URLSearchParams();
    if (this.token) params.set('token', this.token);
    if (download) params.set('download', '1');
    return `${this.baseUrl}/api/files/${fileId}/content?${params.toString()}`;
  }

  /** 订阅服务端事件流，返回取消订阅函数。 */
  subscribe(path: string, onEvent: (event: { kind: string; payload: unknown }) => void): () => void {
    const params = new URLSearchParams();
    if (this.token) params.set('token', this.token);
    const source = new EventSource(`${this.baseUrl}${path}?${params.toString()}`);
    source.addEventListener('update', (message) => {
      try {
        const parsed = JSON.parse((message as MessageEvent).data) as {
          kind: string;
          payload: unknown;
        };
        onEvent(parsed);
      } catch {
        /* 忽略无法解析的事件 */
      }
    });
    return () => source.close();
  }
}

function safeJson(text: string): unknown {
  try {
    return JSON.parse(text);
  } catch {
    return text;
  }
}

export function errorMessage(error: unknown): string {
  if (error instanceof ApiError) return error.message;
  if (error instanceof Error) return error.message;
  return '发生了未知错误，请重试。';
}
