# Proposal

## Why

现有列表以协议名标识工作区，无法同时表达同一协议的服务端、客户端和对等端。服务工作区自带的「连接与验证」针对配套的受管目标，用户需要单独的 HTTP Client 工作区，填写另一台设备的目标和请求参数，执行一次请求或按次数重复测试。

## What Changes

- 增加独立的 **HTTP Client**。Web 可填 HTTP 方法、完整 URL、请求头、请求体和超时，查看响应，并在重新打开时带出最近一次受理的参数。实际 HTTP/HTTPS 请求由管理机发送，沿用现有管理接口的访问范围。
- 后端统一调度单次和重复请求。Web 支持指定次数和间隔、查看进度和手动停止，新开标签页可看到并停止同一轮。CLI 提供单次请求。
- 将目录条目定义为「协议 + 角色」的工作区，由后端同时提供协议、角色和显示名称。角色使用 `service`、`client`、`peer`，名称使用 Server、Broker、Gateway、Receiver、Peer 等实际角色后缀。
- **BREAKING** 同步切换现有条目的公开 ID、CLI 参数和文档示例，例如 `http-server`、`mqtt-broker`、`bfd-peer`。现有本地配置在加载时一次性迁移，沿用实例标识、保存及生效配置和所属资源。
- 本阶段新增的主动请求工作区为 HTTP Client。其他客户端和 BFD 手动 Poll 留给各自后续变更。具备主动操作的对等端未来可在「连接与验证」之后展示独立的「主动请求」区块。

## Capabilities

### New Capabilities

- `protocol-role-catalog` 提供统一的协议角色目录、命名和公开 ID，以及旧存量配置的一次性迁移。
- `http-client-workspace` 提供 HTTP Client 请求编辑、参数记忆、后端执行与跨标签页查看，以及 CLI 单次请求。

### Modified Capabilities

## Impact

涉及 Rust 管理端的目录、配置持久化、HTTP 请求执行、任务状态与 API，React 工作区导航及 HTTP Client 界面，`plabctl`、共享说明、相关测试与脚本。现有镜像仍由各自的资产标识匹配，现有服务依其原有实例和配置恢复。
