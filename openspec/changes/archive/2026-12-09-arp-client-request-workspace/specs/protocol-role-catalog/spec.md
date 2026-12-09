# 协议角色目录变更规范

## MODIFIED Requirements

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
