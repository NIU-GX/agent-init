import { Type } from "@earendil-works/pi-ai";

export default function (pi) {
  const taskId = process.env.AGENT_INIT_TASK_ID;
  pi.registerTool({
    name: "setup_action",
    label: "准备并验证客户端",
    description: "操作当前用户已选定的客户端。inspect 检查安装、制品和档案；detect 核实是否已有安装；download 取得并校验制品；install 安装已校验制品；configure 将授权模型和协议写入启动档案；verify 用真实客户端测试连接。工具返回当前状态和 allowedActions。根据结果自行选择下一步，修正被拒绝的调用，直到 ready。",
    parameters: Type.Object({
      action: Type.Union(["inspect", "detect", "download", "install", "configure", "verify"].map(name => Type.Literal(name))),
      candidate: Type.Optional(Type.Union([Type.Integer({ minimum: 1 }), Type.Null()], { description: "仅 configure 可选，授权候选编号。保留已有选择时省略或填 null。" })),
      protocol: Type.Optional(Type.Union([Type.String(), Type.Null()], { description: "仅 configure 可选，取自当前任务 protocols。保留已有协议时省略或填 null。" })),
    }, { additionalProperties: false }),
    async execute(_id, params, _signal, _update, ctx) {
      const result = await ctx.ui.input("setup_action", JSON.stringify({ ...params, taskId }));
      return { content: [{ type: "text", text: result ?? "工具未收到宿主结果，请重新检查任务状态。" }], details: {} };
    },
  });
}
