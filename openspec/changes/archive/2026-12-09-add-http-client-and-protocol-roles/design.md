# Design

## Context

动机见 [proposal.md](proposal.md)，行为约定见 [协议角色目录](specs/protocol-role-catalog/spec.md) 和 [HTTP Client 工作区](specs/http-client-workspace/spec.md)。

`backend/src/api.rs` 目前直接由旧 ID 生成目录名称。CLI 先按目录 ID 定位条目，再取 `workspace.id` 调用实例 API。目录 ID 同时被镜像选择、部分镜像标签和说明目录使用。容器归属则由部署 ID、实例 ID 和配置指纹确定，PROFINET 的网络和持久卷也绑定部署及实例标识。

`Instance` 以 Docker 生命周期为基础，有启用、应用配置和接管状态。内置验证依赖已运行的指定服务及固定用例。已有 Web 轮询和 CLI 等待流程使用任务 ID 与管理端会话 ID，可沿用其状态核对方式。

## Goals / Non-Goals

**Goals**

- 统一公开目录、说明和命令入口的角色信息，保留现有运行资源的身份。
- 将 HTTP Client 的表单持久化、请求任务与既有容器生命周期分开，Web 和 CLI 复用同一套单次请求执行逻辑。
- 由管理端维护串行发送与停止边界，以普通状态查询支持跨标签页接续。

**Non-Goals**

- 其他独立客户端、BFD 手动 Poll 以及具体对等端的主动请求表单由后续变更交付。
- 请求集合、环境变量、脚本、并发压测和跨管理端重启的任务恢复属于后续能力。首版只记住最近一次受理的请求参数。

## Decisions

### 后端目录记录协议、分类和公开 ID

每条后端目录描述包含 `id`、`protocol`、`role` 和 `name`。其中 `id` 是 Web、API 路径和 CLI 的唯一公开入口，`protocol` 标识例如 `http`，`role` 是分组分类。具体后缀由后端显式登记。根据统一规则拼接 `-server` 更短，但会掩盖 Broker、Gateway、Member 和 Peer 的用途。专用名称也只表达角色，界面通过工作区实际提供的操作决定按钮。

| 现有公开 ID | 新公开 ID | 协议 | 分类 | 显示名称 |
| --- | --- | --- | --- | --- |
| `http` | `http-server` | `http` | `service` | HTTP Server |
| `dns` | `dns-server` | `dns` | `service` | DNS Server |
| `mqtt` | `mqtt-broker` | `mqtt` | `service` | MQTT Broker |
| `telnet` | `telnet-server` | `telnet` | `service` | Telnet Server |
| `iec104` | `iec104-server` | `iec104` | `service` | IEC 104 Server |
| `mqtt-sn` | `mqtt-sn-gateway` | `mqtt-sn` | `service` | MQTT-SN Gateway |
| `rtp` | `rtp-receiver` | `rtp` | `service` | RTP Receiver |
| `rtcp` | `rtcp-receiver` | `rtcp` | `service` | RTCP Receiver |
| `dlt645` | `dlt645-meter` | `dlt645` | `service` | DL/T645 Meter |
| `iec101` | `iec101-slave` | `iec101` | `service` | IEC 101 Slave |
| `bfd` | `bfd-peer` | `bfd` | `peer` | BFD Peer |
| `vxlan` | `vxlan-arp-responder` | `vxlan` | `service` | VXLAN ARP Responder |
| `arp-client` | `arp-client` | `arp` | `client` | ARP Client |
| `custom-ethernet` | `custom-ethernet-responder` | `custom-ethernet` | `service` | Custom Ethernet Responder |
| `igmp` | `igmp-member` | `igmp` | `service` | IGMP Member |
| `mpls` | `mpls-icmp-echo-responder` | `mpls` | `service` | MPLS ICMP Echo Responder |
| `profinet` | `profinet-target` | `profinet` | `service` | PROFINET DCP/PTCP Target |
| 新增 | `http-client` | `http` | `client` | HTTP Client |

目录、说明、schema 和 CLI 从注册信息获取公开 ID，页面服务组件继续使用各自匹配的配置类型。镜像查找、能力标签、受管网络和持久卷用其既有的资产及运行标识。为同版 Web 与 CLI 执行一次切换比长期维护新旧两套公开名称更清晰。静态说明、命令模板、开发脚本和测试夹具同步采用新 ID，镜像内原有脚本参数或标签按其实际调用约定处理。

HTTP Client 目录项直接打开独立组件，使用请求参数和任务状态。ARP Client 仍使用其常驻请求器界面，BFD Peer 仍使用其常驻对等会话界面。对等端未来新增主动操作时，页面可在「连接与验证」后用独立面板显示对应操作。

Web 独立加载并应用 `/api/protocols` 的响应。Docker 环境和镜像资产查询各自更新诊断状态，查询失败或超时只影响相应诊断展示。HTTP Client 的可用性和页面操作取自管理端及 HTTP Client 自身状态。新开页面时，即使 Docker 查询始终未返回，用户仍能打开工作区、发送和停止。

### HTTP Client 请求由管理端原生执行

管理端复用 Rust 异步 HTTP 客户端，启用 HTTPS，使用正常证书链和名称校验。现有 `reqwest` 只开启 JSON 功能，新增 TLS 依赖需配套更新锁文件、离线准备和第三方许可。以系统信任为基础，并信任项目已有公开实验室证书。实验室 HTTPS 仍通过与证书匹配且在管理机可解析的域名访问。

请求字段使用现有常见方法集合、绝对 HTTP/HTTPS URL、按顺序输入的请求头、可选 UTF-8 文本体和毫秒超时。JSON 作为文本体发送，可通过 Content-Type 表明格式。应用校验字段后原样提交内容给 HTTP 库，由库处理协议分帧。请求允许管理机可达范围内的目标，禁用隐式代理、重定向跟随和自动重发，便于用户通过指定次数解释对端收到的流量。HTTP 状态单独记录，连接、TLS、超时和响应读取异常各自报告。

浏览器直接请求受跨域读取和浏览器网络位置影响。一次性 Docker 客户端适合依赖镜像的协议验证。原生执行让 Web 与 CLI 围绕同一管理机视角工作，并使 HTTP Client 可在 Docker 不可用时执行。

### 任务受理、串行时序和结果查询

在管理端用独立的 HTTP Client 状态记录当前或最近一轮任务。受理阶段在同一状态门下完成会话核对、提交去重、输入校验、并发检查和表单写入。参数文件替换后发布受理回执与运行 ID，再启动任务。任务使用独立的请求快照，等待网络或间隔期间释放状态锁。现有用于管理 Docker 资源的 `control.lock` 继续处理现有的资源操作。

- `GET /api/clients/http-client` 返回最近表单、运行限制、当前或最近的任务快照以及管理端会话 ID。
- `POST /api/clients/http-client/runs` 接收 Web 或 CLI 在发送前生成的 `request_id` 和从工作区状态取得的 `session_id`。受理返回 HTTP 202、原提交 ID、运行 ID 和会话 ID。单次采用次数 1。当前会话中，重复提交仍有回执的 ID 返回原回执，新的提交与活动任务冲突时返回忙碌。会话不匹配时拒绝受理。
- `GET /api/clients/http-client/submissions/{request_id}` 查询原受理回执。回执仅保留标识、受理状态和参数保存耐久性提示，在当前会话内保留最新 256 条，独立于运行详情的替换。找不到回执时返回明确错误与当前会话 ID。
- `GET /api/clients/http-client/runs/{id}` 查询指定运行，供 CLI 等待和准确识别结果替换。
- `POST /api/clients/http-client/runs/{id}/stop` 按 ID 停止该轮。对同一已停止任务重复操作返回现有状态，过期 ID 返回明确错误。

Web 和 CLI 在发出 POST 前记录两个 ID。202 丢失或提交超时时，恢复只查询原提交 ID，并在会话匹配后跟踪对应的运行。回执已淘汰、查询不到或会话已变化时，显示受理结果不确定并给出原提交标识。去重与回执的保留范围一致，恢复流程全程只读。用户再次主动执行时生成新 ID。

进入每一轮前在状态锁内检查停止标记并登记本次在途。开始后的第一轮直接发送。每轮响应读完、达到读取上限或执行错误后，保存该次结果，再用单调计时等待配置间隔。停止时唤醒间隔等待，禁止登记后续轮次。已登记的在途请求在原有超时内结束，状态从「停止中」收敛为「已停止」。计数区分计划、开始、完成、收到响应和执行错误。响应返回的 4xx/5xx 计入收到响应，用户仍能按状态码判断目标表现。

前端调度可简化后端接口，适合页面在场时的短操作。后端调度让关闭标签页、切换工作区或刷新时的节奏一致。前端进入页面时立即读取后端快照，活动时用现有短轮询方式更新，回到页面时刷新。轮询响应按会话和运行身份匹配。后端保留有界内存状态，管理端重启后旧会话的任务报告中断，新的任务只能由用户再次发起。

### 参数、结果与 CLI

将最近一次受理的参数写入管理端数据目录内的独立状态文件 `http-client-last-request.json`。临时文件以 `0600` 创建，同步内容后原子替换。文件替换前失败时拒绝受理，保持原文件和最近参数，目标无本次流量。替换成功是可见内容的提交点。随后若父目录同步失败，管理端接受任务并更新当前表单，在回执和状态中标记保存耐久性未确认。若随后异常掉电，重启后可能读到上一次已同步的文件。Web 和 CLI 展示该提示并继续跟踪原任务。

该文件与实例配置采用独立的 schema 和状态。授权或会话类请求头（如 Authorization、Proxy-Authorization、Cookie）按名称大小写无关地清除值后持久化。任务状态和日志同样隐去这些值，响应中的 Set-Cookie 值在共享结果中脱敏。普通请求体和 URL 是用户明确要记住的表单内容。标准安装的普通卸载和重装保留此文件。purge 只删除默认数据目录下的这一已知参数文件，标准安装在 purge 后重装时打开空表单。自定义数据目录由其使用者管理。

首版参数取值为次数 1 至 100、间隔 0 至 60,000 毫秒、超时 1 至 120,000 毫秒。请求输入按 JSON 解码后的 UTF-8 字节计，正文上限 256 KiB，URL 上限 8 KiB，请求头最多 64 项且名称和值合计上限 16 KiB。提交 API 单独用 2 MiB 的 JSON 载荷上限，给转义后的文本、请求头和结构字段留足空间。页面读后端约束，字段超限明确指出字段，JSON 载荷超限返回 HTTP 413。现有其他路由继续使用原有的载荷约束。

最近一轮各次结果保留摘要，详细响应保留最近一次。响应头和正文分别有 16 KiB 和 64 KiB 的展示上限，大内容带截断标记。UTF-8 正文按文本显示，非文本正文以有限二进制预览表示。启动和停止均以状态回读核对，关闭页面释放轮询资源。

CLI 采用 `plabctl request http-client --method GET --target-url URL`，支持请求头、文本请求体和请求超时。`--target-url` 指向业务目标，现有全局 `--url` 仍指向管理端。CLI 提交次数 1，使用原提交、运行与会话 ID 匹配结果。收到有效 HTTP 响应时返回响应状态及内容，传输错误、拒绝、等待超时或结果替换使用现有 CLI 错误语义。默认总等待期限为 120 秒与「向上取整的目标超时秒数加 30 秒」两者中的较大值，覆盖提交及查询开销。用户显式指定的 `--timeout` 控制总等待期限。等待期限耗尽时停止 CLI 等待，返回 `request_id`、`session_id` 及已取得的 `run_id`，由管理端继续处理已受理任务。

## Risks / Trade-offs

- 目录 ID 曾参与镜像、说明和脚本分派 → 用统一目录显式映射，验证原镜像能力标签及现有验证入口。
- 多标签页可能同时开始或停止 → 服务端原子受理、按运行 ID 停止，并覆盖两个入口同时提交和旧停止请求的竞争。
- 长响应可能耗尽管理端资源 → 逐块读取并限制预览，保存最近一轮的有限摘要与一份详细响应。
- 在途请求可能在停止受理后仍产生远端效果 → 保留该次真实结果，界面显示「停止中」，并在在途请求结束后显示「已停止」。

## Migration Plan

1. 升级准备时备份本地实例配置及部署归属信息。新版加载旧版 schema 1 或 2 时，先验证旧条目和部署归属标记，再依表迁移协议角色 ID，并校验新的工作区集合。
2. 同一次原子写入提交迁移结果和 schema 3。校验失败时保留原文件。原实例 ID、部署 ID、启用状态、保存配置、生效配置及其指纹一并带入。迁移无须调用 Docker，运行资源在原接管流程按原归属继续核对。新装和普通运行期写入共用当前 schema 版本，覆盖保存、启停意图及操作结果入盘。
3. 用新 ID 读回已运行和未启用的工作区，再用新 ID 保存草稿和启停后重启管理端，核对版本、实例 ID、保存和生效快照。另核对旧镜像的启动及内置验证、PROFINET 使用的原持久卷。回退需要先停止新版管理端，再恢复备份的旧版配置，与原部署的资源归属配合使用。
