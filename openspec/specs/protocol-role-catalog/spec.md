# protocol-role-catalog Specification

## Purpose

按构建时登记的公开角色 ID 统一 Web、API 和 CLI 工作区。每次全新部署使用独立身份及私有状态，只管理归属明确的本部署资源。

## Requirements

### Requirement: 协议角色工作区目录

协议目录 SHALL 以构建时注册的「协议 + 角色」工作区为条目，每项提供唯一的公开 ID、协议标识、角色分类和显示名称。角色分类为 `service`、`client` 或 `peer`。显示名称 SHALL 按实际用途采用 Server、Broker、Gateway、Receiver、Peer 等后缀。

#### Scenario: 同一协议提供服务端和客户端
- **WHEN** 用户在协议目录中查找 HTTP
- **THEN** Web 的「协议 + 角色」导航显示 HTTP Server 和 HTTP Client 两项，并按两项计数
- **AND** 两项分别使用 `http_server` 和 `http_client`，协议标识均为 `http`，角色分别为 `service` 和 `client`

#### Scenario: 角色名称和实际操作
- **WHEN** 用户在 Web、目录 API 或 `plabctl` 中查看首批发布
- **THEN** 目录仅包含 HTTP Server、HTTP Client 和 BFD Peer，分别提供实例管理、请求任务和 Peer 管理操作
- **AND** 其他角色没有发布入口，不能通过旧入口或部署后放入模块文件恢复运行

### Requirement: 角色标识一致性

系统 SHALL 对所有发布及测试角色使用匹配 `^[a-z][a-z0-9]*(_[a-z0-9]+)*$` 的唯一 `role_id`。发布集为 `http_server`、`http_client`、`bfd_peer`。Web 页面键和 URL 参数、API 路径和目录、CLI、配置文档及容器角色标签 SHALL 使用相同的值。协议名、角色分类、实例 ID 和镜像引用各自独立。

#### Scenario: 旧标识与当前部署冲突
- **WHEN** 调用方提供旧标识，或配置和容器携带旧角色值
- **THEN** 系统拒绝以别名或分隔符替换定位当前工作区，保留冲突数据与资源
- **AND** 未发布角色的 Web 链接提示重新选择，不自动打开其他工作区

### Requirement: 公开 ID 切换

Web、API 和 `plabctl` SHALL 使用当前构建登记的公开 ID 定位同一已发布工作区。目录和说明 SHALL 返回同源的协议、角色和名称；系统 SHALL NOT 为旧 ID、路由或协议专用 flags 保留兼容入口。

#### Scenario: 按新名称操作已有服务
- **WHEN** 调用方以 `http_server` 打开服务角色，通过页面或统一 CLI/API 入口查询状态、配置、接入说明或发起验证
- **THEN** 各入口定位本部署的同一工作区，并使用该角色公开的操作

#### Scenario: 调用公开接口时传入旧 ID
- **WHEN** 调用方使用旧公开 ID `http` 查询角色说明或作为 CLI 的工作区参数
- **THEN** 调用返回未知角色或参数错误，不会启动服务

### Requirement: 新部署状态与资源归属

新版 SHALL 以全新部署身份初始化，只读写当前系统格式的私有状态，不导入、转换或覆盖旧部署状态。系统 SHALL 只管理能确认属于本部署及对应角色和用途的资源；归属冲突 SHALL 报错，不接管、停止或清理旧部署及其他未确认归属的资源。重复配置 SHALL 报错，不用运行资源去重替代配置校验。

#### Scenario: 配置目录或资源与旧部署冲突
- **WHEN** 新版状态位置存在非当前格式的数据，或所需端口、资源名已被旧部署或其他应用占用
- **THEN** 对应初始化或操作报告冲突，不改写旧状态，不接管或删除冲突资源

#### Scenario: 重启同一新版部署
- **WHEN** 操作者保存配置或对新版的受管实例执行生命周期操作，再重启同一新版部署
- **THEN** 配置及生命周期状态反映已完成的操作，服务仍定位本部署的同一工作区；保存和生效的配置可区分
- **AND** HTTP Client 有限任务不因管理端重启自动重发
