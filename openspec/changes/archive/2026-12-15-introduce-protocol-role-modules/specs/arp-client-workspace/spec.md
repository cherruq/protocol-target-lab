# Spec Delta

## REMOVED Requirements

### Requirement: 按操作填写请求
**Reason**: 首批发布不注册 ARP Client，旧请求页面与运行入口退出活动构建。
**Migration**: 不提供首批替代入口；后续按新契约重做时，从变更前 Git 版本查阅原规范与实现。

### Requirement: 请求面板和发送区
**Reason**: 首批发布没有可用的 ARP 请求页面。
**Migration**: 保留现有交互作为后续 Client 页面迁移参考，不将其布局变成强制契约。

### Requirement: 有限次数执行
**Reason**: 首批发布不通过旧入口执行 ARP 请求。
**Migration**: 后续迁移时保留受理快照、有限串行轮次及逐轮证据。

### Requirement: 跨页面查看和停止
**Reason**: 首批发布不开放旧 ARP 任务管理入口。
**Migration**: 后续按顶层共享工作区契约重新提供请求回执、跨入口查看和指定运行停止。

### Requirement: 内置验证的独立运行
**Reason**: 首批发布不从旧 CLI/API 启动 ARP 验证。
**Migration**: 后续若保留为公开业务操作，按新契约让 Web 与 CLI 均可调用。

### Requirement: 升级交接
**Reason**: 首批不提供旧 ARP 工作区停止入口或升级交接。
**Migration**: 由操作者在旧部署中处置旧资源；新版不会自动处理它们。
