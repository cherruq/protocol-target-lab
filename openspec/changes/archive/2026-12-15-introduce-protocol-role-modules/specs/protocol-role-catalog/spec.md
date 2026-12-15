# Spec Delta

## MODIFIED Requirements

### Requirement: 协议角色工作区目录

协议目录 SHALL 以构建时注册的「协议 + 角色」工作区为条目，每项提供唯一的公开 ID、协议标识、角色分类和显示名称。角色分类为 `service`、`client` 或 `peer`。显示名称 SHALL 按实际用途采用 Server、Broker、Gateway、Receiver、Peer 等后缀。

#### Scenario: 同一协议提供服务端和客户端
- **WHEN** 用户在协议目录中查找 HTTP
- **THEN** Web 的「协议 + 角色」导航显示 HTTP Server 和 HTTP Client 两项，并按两项计数
- **AND** 两项分别使用 `http-server` 和 `http-client`，协议标识均为 `http`，角色分别为 `service` 和 `client`

#### Scenario: 角色名称和实际操作
- **WHEN** 用户在 Web、目录 API 或 `plabctl` 中查看首批发布
- **THEN** 目录仅包含 HTTP Server、HTTP Client 和 BFD Peer，分别提供实例管理、请求任务和 Peer 管理操作
- **AND** 其他角色没有发布入口，不能通过旧入口或部署后放入模块文件恢复运行

### Requirement: 公开 ID 切换

Web、API 和 `plabctl` SHALL 使用当前构建登记的公开 ID 定位同一已发布工作区。目录和说明 SHALL 返回同源的协议、角色和名称；系统 SHALL NOT 为旧 ID、路由或协议专用 flags 保留兼容入口。

#### Scenario: 按新名称操作已有服务
- **WHEN** 调用方以 `http-server` 打开服务角色，通过页面或统一 CLI/API 入口查询状态、配置、接入说明或发起验证
- **THEN** 各入口定位本部署的同一工作区，并使用该角色公开的操作

#### Scenario: 调用公开接口时传入旧 ID
- **WHEN** 调用方使用旧公开 ID `http` 查询角色说明或作为 CLI 的工作区参数
- **THEN** 调用返回未知角色或参数错误，不会启动服务

## ADDED Requirements

### Requirement: 新部署状态与资源归属

新版 SHALL 以全新部署身份初始化，只读写当前系统格式的私有状态，不导入、转换或覆盖旧部署状态。系统 SHALL 只管理能确认属于本部署及对应角色和用途的资源；归属冲突 SHALL 报错，不接管、停止或清理旧部署及其他未确认归属的资源。重复配置 SHALL 报错，不用运行资源去重替代配置校验。

#### Scenario: 配置目录或资源与旧部署冲突
- **WHEN** 新版状态位置存在非当前格式的数据，或所需端口、资源名已被旧部署或其他应用占用
- **THEN** 对应初始化或操作报告冲突，不改写旧状态，不接管或删除冲突资源

#### Scenario: 重启同一新版部署
- **WHEN** 操作者保存配置或对新版的受管实例执行生命周期操作，再重启同一新版部署
- **THEN** 配置及生命周期状态反映已完成的操作，服务仍定位本部署的同一工作区；保存和生效的配置可区分
- **AND** HTTP Client 有限任务不因管理端重启自动重发

## REMOVED Requirements

### Requirement: 存量配置迁移与资源归属

**Reason**: 本次破坏性重构不升级旧状态、不沿用旧实例身份、不接管旧资源。
**Migration**: 以独立状态位置和部署身份安装新版，按新版配置重新建立所需工作区。旧部署由操作者另行处置；新版无迁移程序。
