# protocol-role-catalog Specification

## Purpose

为同一协议的不同角色提供独立、可查找的工作区，统一 Web、API 和命令行使用的名称与标识，并使已经部署的协议工作区能够在改名后继续使用原有配置和资源。

## Requirements

### Requirement: 协议角色工作区目录

协议目录 SHALL 以「协议 + 角色」工作区为条目，每项提供唯一的公开 ID、协议标识、角色分类和显示名称。角色分类为 `service`、`client` 或 `peer`。显示名称 SHALL 按实际用途采用 Server、Broker、Gateway、Receiver、Peer 等后缀。

#### Scenario: 同一协议提供服务端和客户端
- **WHEN** 用户在协议目录中查找 HTTP
- **THEN** Web 的「协议 + 角色」导航显示 HTTP Server 和 HTTP Client 两项，并按两项计数
- **AND** 两项分别使用 `http-server` 和 `http-client`，协议标识均为 `http`，角色分别为 `service` 和 `client`

#### Scenario: 角色名称和实际操作
- **WHEN** 用户在 Web、目录 API 或 `plabctl` 中查看 MQTT、MQTT-SN、BFD 或 ARP
- **THEN** 对应名称为 MQTT Broker、MQTT-SN Gateway、BFD Peer 和 ARP Client，角色依次为 `service`、`service`、`peer` 和 `client`
- **AND** 工作区展示自己支持的操作。BFD Peer 提供常驻实例操作，HTTP Client 和 ARP Client 提供请求操作。仍在交接的旧 ARP 实例提供状态和显式停止入口

### Requirement: 公开 ID 切换

Web、API 和 `plabctl` SHALL 使用含具体角色的公开 ID 定位相同的工作区。旧 ID SHALL 仅由存量配置迁移识别。目录和说明 SHALL 返回同源的协议、角色和名称。

#### Scenario: 按新名称操作已有服务
- **WHEN** 用户执行 `plabctl describe mqtt-broker`、`plabctl show http-server` 或进入相应工作区
- **THEN** 命令和页面定位同一个服务工作区，并返回对应的 schema、配置及现有操作
- **AND** 通过新 ID 仍可查询原服务的接入信息并运行其内置验证

#### Scenario: 调用公开接口时传入旧 ID
- **WHEN** 调用方使用旧公开 ID `http` 查询角色说明或作为 CLI 的工作区参数
- **THEN** 调用返回未知工作区或参数错误

### Requirement: 存量配置迁移与资源归属

升级时系统 SHALL 将有效的存量配置一次性迁移到新公开 ID，保留部署和实例标识、启用意图、保存配置及生效配置。系统 SHALL 通过现有归属信息确认容器、网络和持久卷，并保持镜像能力与实际资产版本的匹配。

#### Scenario: 升级已有启用和停用的工作区
- **GIVEN** 旧版配置包含已启用的服务、已停用的工作区，以及保存配置和生效配置不同的工作区
- **WHEN** 新版管理端加载配置
- **THEN** 目录以新 ID 各显示原工作区一次，并保持启用意图及两个配置快照
- **AND** 同一部署、实例和配置对应的现有资源仍可通过新 ID 找到，后续重启管理端不会重复创建工作区

#### Scenario: 升级后正常保存或执行生命周期操作
- **WHEN** 迁移后用户以新 ID 保存草稿，或对升级后的工作区执行启停操作，再重启管理端
- **THEN** 配置仍使用新 schema 和原实例标识，保存配置、生效配置及启用状态反映刚完成的操作，工作区以新 ID 正常读回

#### Scenario: 迁移时发现冲突或归属不匹配
- **WHEN** 旧配置失效、多个条目映射到同一新 ID，或存量归属校验失败
- **THEN** 系统报告明确的配置或归属错误，并保留原配置文件和资源供排查
