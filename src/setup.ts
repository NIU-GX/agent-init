import { invoke, isTauri } from "@tauri-apps/api/core";

export interface Platform {
  id: string;
  name: string;
  available: boolean;
}

export interface Catalog {
  platforms: Platform[];
  message?: string;
  canRetry?: boolean;
}

export const platformCards: Platform[] = [
  { id: "codex", name: "Codex", available: false },
  { id: "claude", name: "Claude", available: false },
  { id: "gemini", name: "Gemini", available: false },
];

export const phases = [
  { id: "detect", name: "检查设备" },
  { id: "download", name: "下载安装包" },
  { id: "install", name: "安装客户端" },
  { id: "configure", name: "配置密钥" },
  { id: "verify", name: "验证连接" },
] as const;

export interface SetupTask {
  id: string;
  status: "running" | "failed" | "cancelled" | "ready";
  phase: typeof phases[number]["id"] | "upgrade";
  message: string;
  preparation?: "reuse" | "upgrade" | "install";
  installed: boolean;
  canRetry: boolean;
  needsArtifacts?: boolean | null;
  downloaded?: number;
  total?: number;
}

function request<T>(action: object): Promise<T> {
  if (!isTauri()) return Promise.reject("请在桌面客户端中继续。");
  return invoke<T>("setup_execute", { action });
}

export const setup = {
  desktop: isTauri,
  catalog: () => request<Catalog>({ type: "catalog" }),
  hasKey: (platform: string) => request<boolean>({ type: "hasKey", platform }),
  task: (platform: string) => request<SetupTask | null>({ type: "task", platform }),
  start: (platform: string, key: string | null) => request<SetupTask>({ type: "start", platform, key }),
  snapshot: (taskId: string) => request<SetupTask>({ type: "snapshot", taskId }),
  retry: (taskId: string) => request<SetupTask>({ type: "retry", taskId }),
  cancel: (taskId: string) => request<SetupTask>({ type: "cancel", taskId }),
  launch: (taskId: string, directory: string | null) => request<void>({ type: "launch", taskId, directory }),
  chooseDirectory: () => request<string | null>({ type: "chooseDirectory" }),
  removeKey: (platform: string) => request<void>({ type: "removeKey", platform }),
};

const messages: Record<string, string> = {
  invalidKey: "密钥无效，请检查后再试。",
  permission: "Token Matrix 拒绝了读取模型列表的请求，请检查密钥权限。",
  emptyModelList: "这把密钥的模型列表为空，请检查是否已开通模型。",
  probeQuota: "这把密钥的可用额度不足。",
  piInference: "安装助手暂时无法调用模型，请稍后重试。",
  piInferenceTimeout: "安装助手选择模型超时，请稍后重试。",
  piChoice: "安装助手未能选出有效模型，请重试。",
  piTimeout: "安装助手启动超时，请重试。",
  piStart: "安装助手启动失败，请检查安装包后重试。",
  piRpc: "安装助手通信中断，请重试。",
  noPiModel: "模型列表中没有安装助手可使用的模型，请检查密钥的模型权限。",
  piProtocol: "当前安装方案使用的连接方式暂未支持。",
  rateLimited: "请求过于频繁，请稍后重试。",
  network: "暂时无法连接服务，请检查网络后重试。",
  protocol: "服务返回的信息有误，请稍后重试。",
  digestMismatch: "安装信息校验失败，请稍后重试。",
  storage: "暂时无法访问系统密钥库，请检查后重试。",
  unavailable: "暂未提供适用于此设备的安装方案。",
  desktopAdapterMissing: "此桌面产品缺少配置或连接验证适配。",
  clientBusy: "另一个任务正在使用这个客户端，请稍后重试。",
  configConflict: "客户端连接设置已变化，请重新准备。",
  instanceChanged: "原客户端入口已变化，请重新准备。",
  unsupportedTarget: "这个客户端版本暂未提供自动安装支持。",
  launch: "无法打开客户端，请重试。",
};

export function describeError(error: unknown): string {
  return typeof error === "string" && Object.prototype.hasOwnProperty.call(messages, error)
    ? messages[error]!
    : "操作未完成，请重试。";
}
