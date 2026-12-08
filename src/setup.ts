import { invoke, isTauri } from "@tauri-apps/api/core";
import { getCurrent, onOpenUrl } from "@tauri-apps/plugin-deep-link";

export interface Platform {
  id: string;
  name: string;
  family: string;
  familyName: string;
  tool: string;
  kind: "desktop" | "cli" | null;
  available: boolean;
  remembered?: boolean;
  recordUnreadable?: boolean;
  canRestore?: boolean;
  skillSource?: "remote" | "local" | null;
  unavailableReason?: string | null;
}

export interface SuiteRow {
  id: string;
  name: string;
  status: "pending" | "running" | "prepared" | "waiting" | "ready" | "failed";
  message: string;
}
export interface SuiteState {
  rows: SuiteRow[];
  running: boolean;
  revision: number;
  startedAt: number;
  events: string[];
}
export interface Catalog {
  suite?: SuiteState;
  platforms: Platform[];
  message?: string;
  canRetry?: boolean;
}

export const phases = [
  { id: "detect", name: "检查设备" },
  { id: "download", name: "下载安装包" },
  { id: "install", name: "安装客户端" },
  { id: "configure", name: "配置密钥" },
  { id: "verify", name: "验证连接" },
] as const;

export interface SetupTask {
  id: string;
  startedAt: number;
  status: "running" | "failed" | "cancelled" | "ready";
  phase: typeof phases[number]["id"] | "upgrade";
  message: string;
  activity?: string | null;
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
  suiteRun: (retry = true) => request<SuiteState>({ type: "suiteRun", retry }),
  suiteStatus: () => request<SuiteState>({ type: "suiteStatus" }),
  suiteConfirm: (component: string) => request<SuiteState>({ type: "suiteConfirm", component }),
  suiteOpen: (component: string) => request<void>({ type: "suiteOpen", component }),
  suiteImport: (component: string) => request<SuiteState>({ type: "suiteImport", component }),
  logPath: () => request<string>({ type: "logPath" }),
  sendFeedback: (report: { platform: string | null; family?: string | null; categories: string[]; description: string; stage: string; elapsedSeconds: number | null }) =>
    request<string>({ type: "sendFeedback", ...report }),
  desktop: isTauri,
  connect: (key: string | null) => request<Catalog | null>({ type: "connect", key }),
  hasKey: (platform: string) => request<boolean>({ type: "hasKey", platform }),
  task: ({ id, family, kind }: Platform) => request<SetupTask | null>({ type: "task", platform: id, family, kind }),
  start: ({ id, family, kind }: Platform) => request<SetupTask>({ type: "start", platform: id, family, kind }),
  snapshot: (taskId: string) => request<SetupTask>({ type: "snapshot", taskId }),
  retry: (taskId: string) => request<SetupTask>({ type: "retry", taskId }),
  cancel: (taskId: string) => request<SetupTask>({ type: "cancel", taskId }),
  launch: (taskId: string, directory: string | null) => request<void>({ type: "launch", taskId, directory }),
  chooseDirectory: () => request<string | null>({ type: "chooseDirectory" }),
  removeKey: (platform: string) => request<void>({ type: "removeKey", platform }),
  restoreConfig: (platform: string) => request<void>({ type: "restoreConfig", platform }),
  forgetInstallation: (platform: string) => request<void>({ type: "forgetInstallation", platform }),
};

// Key carried by an import link (tokenmatrix://connect?key=...), or null for any other link.
export function importedKey(url: string): string | null {
  try {
    const link = new URL(url);
    if (link.protocol !== "tokenmatrix:" || link.hostname !== "connect") return null;
    const key = link.searchParams.get("key")?.trim() ?? "";
    return /^[\x21-\x7e]{8,4096}$/.test(key) ? key : null;
  } catch {
    return null;
  }
}

// Calls handle with the key of the link that opened the app and of every later import link.
// Returns the function that stops listening.
export async function watchImports(handle: (key: string) => void): Promise<() => void> {
  if (!isTauri()) return () => {};
  const deliver = (urls: string[] | null) => {
    for (const url of urls ?? []) {
      const key = importedKey(url);
      if (key) handle(key);
    }
  };
  try {
    const stop = await onOpenUrl(deliver);
    deliver(await getCurrent());
    return stop;
  } catch {
    return () => {};
  }
}

const messages: Record<string, string> = {
  upgradeRequired: "当前版本低于最低要求，请通过原安装渠道完成升级后重试。",
  clientVersionFailed: "无法核实实际安装版本，请检查原安装后重试。",
  restoreConflict: "配置或备份已变化，无法安全还原。请核对客户端配置后重试。",
  recordStorage: "无法读写本机安装记录，请检查应用数据目录的访问权限。",
  withdrawnSkill: "服务端已撤回此平台的安装方案。",
  localSkillMissing: "开发目录中未找到此工具的本地 Skill。",
  localSkillUnavailable: "本地 Skill 尚未提供适用于本机的目标。",
  localSkillInvalid: "此工具的本地 Skill 无法使用。",
  missingSkill: "该平台的安装 Skill 尚未发布，请稍后重试。",
  invalidSkill: "安装服务返回的 Skill 内容无法解析，请稍后重试。",
  invalidManifest: "安装服务返回的客户端清单格式有误，请稍后重试。",
  feedbackKey: "当前 API Key 无法发送反馈，请更换密钥后重试。",
  feedbackNetwork: "暂时无法确认反馈是否送达，请检查网络。也可以手动提供本机日志。",
  feedbackService: "反馈服务未确认接收，请稍后重试或手动提供本机日志。",
  invalidKey: "密钥无效，请检查后再试。",
  permission: "Token Matrix 拒绝了读取模型列表的请求，请检查密钥权限。",
  skillPermission: "当前密钥没有读取此平台 Skill 的权限。",
  emptyModelList: "这把密钥的模型列表为空，请检查是否已开通模型。",
  probeResponse: "客户端回复与本次验证不匹配，请检查 CC Switch 当前启用的条目。",
  clientExit: "客户端执行失败，请检查 CC Switch 当前启用的供应商和模型。",
  probeTimeout: "客户端连接验证超时，可以重新验证。",
  probePermission: "这把密钥没有调用该模型的权限。",
  probeQuota: "这把密钥的可用额度不足。",
  piInference: "安装助手暂时无法调用模型，请稍后重试。",
  piInferenceTimeout: "等待模型回复超时，请重试。",
  piUpstream: "模型网关暂时无法处理请求，请稍后重试。",
  piChoice: "安装助手未能选出有效模型，请重试。",
  piTimeout: "安装助手启动超时，请重试。",
  piStart: "安装助手启动失败，请检查安装包后重试。",
  piRpc: "安装助手通信中断，请重试。",
  noPiModel: "安装助手需要可用的 GPT 模型，请更换有 GPT 权限的 API Key。",
  noClientModel: "当前密钥已没有匹配此平台的模型，请重新连接 API Key。",
  skillChanged: "此平台的安装目标已更新，请重新连接 API Key 后查看。",
  connectionBusy: "安装任务正在运行，请在任务完成或取消后更换 API Key。",
  piGateway: "安装服务返回的模型网关地址有误，请检查此平台的 Skill。",
  piProtocol: "当前安装方案使用的连接方式暂未支持。",
  rateLimited: "请求过于频繁，请稍后重试。",
  network: "暂时无法连接服务，请检查网络后重试。",
  protocol: "服务返回的信息有误，请稍后重试。",
  recoveryIntegrity: "本地恢复记录或脚本未通过完整性校验。",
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
