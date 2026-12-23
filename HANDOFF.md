# 协议目录和共享镜像验收记录

2026-12-15，分支 `refactor/protocol-role-modules`，基线 `ef97079`。本次交付在工作树中。上次三目录重构和早期部署的完整记录可用 `git show ef97079:HANDOFF.md` 查看。

[产品清单](product.json) · [开发指引](docs/role-development.md) · [管理命令](docs/cli.md) · [现行规范](openspec/specs/protocol-module-contract/spec.md) · [变更任务](openspec/changes/group-roles-by-protocol/tasks.md)

## 归属和维护

| 范围 | 实现 |
| --- | --- |
| 产品装配 | 根清单按顺序声明协议和角色。生产目录保持 http_server、bfd_peer、http_client。Rust 静态表、强类型分派、Web 页面映射、构建入口和系统测试允许直接绑定角色 |
| 三个目录 | 在 backend/src/protocols、frontend/src/protocols、protocols 下使用同一套协议名和完整角色 ID。角色专属内容留在各自目录。同协议共用逻辑、组件、说明和交付资源归入相邻 common。跨协议适配器与组件使用各技术层的 shared |
| 共享内容 | HTTP 的实验 TLS 资料和下载处理由 HTTP 持有。67 条跨协议说明沿用管理端目录。Web 和 CLI 均读取管理端汇总结果。构建工具、许可与通用工程输入集中维护 |
| 镜像 | 独占镜像由角色定义。共享镜像由协议定义，角色引用 image_id。一个逻辑镜像对应一个默认配置项、一次构建和一份归档。API 的 image_id 仍为 Docker 实际标识。归属检查使用部署、角色、实例、用途和容器 ID |
| 测试集 | test_counter 继续验证无镜像角色。test_pair 的两个角色共享校验、前端组件、执行库、镜像、说明与联合测试，各自选择入口。两种测试构建单独启用，生产包中没有测试角色 |
| 兼容性 | 配置保持 v5，旧 v5 的私有状态文件名、环境变量和标签不变。新导入器只接受 v3，旧 v2 资源和旧管理器配套保留。导入前预检全部镜像归档，加载后检查每个消费者的能力要求 |

## 交付物

- [Ubuntu 24.04 amd64 本地快照](dist/protocol-target-lab_0.24.0+git.snapshot.20261215171802.ef97079.dirty_amd64.deb)，SHA256 为 `1e2f9d3948c62e832f1b3ef4c49bb7d99df88808338761c080110dd7db06c764`。
- [v3 生产资源清单](dist/role-assets-171802/manifest.json) 与同目录的三个归档、52 份源文件。部署时使用完整目录。清单 SHA256 为 `a3559fdefafe263c9dbc621ad9fe7f4a151a40818ccfd751af7952ff0c4b50d2`。
- [本机验收摘要](.local/evidence/protocols-1718/acceptance) 和 [源码摘要](.local/evidence/protocols-1718/SHA256SUMS)。交付物、证据、本地 AGENTS.md 均受 Git 忽略规则管理。下表的记录名相对于 `.local/evidence/protocols-1718/`。

## 复查和验证

| 项目 | 结果 | 记录 |
| --- | --- | --- |
| 对外契约 | 用旧包和新管理器分别生成规范化快照，排除临时路径和部署、会话、容器身份后，角色目录、配置、指纹、schema 与说明逐字节一致。三个生产镜像标签一致，HTTP Client 镜像中的执行器摘要与独立构建一致 | stable-before、stable-after、contract-diff、final-image-check、after-labels |
| 本地回归 | 默认、test-role、test-pair 各 52 项 Rust 测试，三组严格 Clippy，33 项前端测试，HTTP 和 BFD Worker 分别 10 和 22 项。12 项边界测试。依赖校验、两种离线构建、ShellCheck、Ruff 和 OpenSpec 严格校验通过 | test、test-role、pair-rust、lints*、verify、offline、ubuntu-restored、specs、guards |
| 交付反例 | 缺少交付文件、越界路径、逆向依赖、混用测试和生产镜像等被拒绝。v2、错误绑定、重复镜像、摘要错误、错误文件名和符号链接均在加载前拒绝。完整生产导入成功 | inventory、negative-import、asset-import、release-digests |
| 共享能力 | 5 个角色全量导出 4 份镜像。按单个测试角色导出一份共享镜像，包含两个入口和公共库。缺失或错误镜像时两个消费者均不可用，生产角色未受影响。实测 Web、CLI、API、日志、独立容器和单侧停止重启 | combined-log、shared-check、missing-pair、final-pair、pair-vm、pair-import、deploy-pair |
| 可逆演练 | 独立副本调整 HTTP 验证上限、说明及独占镜像。调整公共库和组件后两个入口均显示新行为。修改角色默认输入仅涉及其页面。移除一个角色及其绑定、调整联合测试和说明归属后，另一角色独立构建并运行，镜像不含已移除的入口 | drill、pair-drill、*-drill、drill-removed-build |
| 部署演练 | 只变更协议清单中的共享镜像版本，验证新默认值、导出及实际单次传输。测试完成后恢复正式三角色快照 | version-only.diff、drill-deploy、version-install、version-restore |
| 服务和浏览器 | HTTP smoke 57 项，HTTP 54 组和 BFD 6 组共 208 项检查，均确认清理。停掉验证源容器后任务按预期失败。三页面各验证 320、390、1440 像素，核对草稿、连接地址、日志和 CLI 中止 Web 请求 | smoke、matrix-final、source-change-final、package-pages、endpoint-result、package-flows、public-tests |
| 安装换版 | 两台新建 Ubuntu 24.04.5 amd64 临时机。干净安装和 73d0601 换版，错误镜像预检保持旧 PID 和文件不变。旧 v4 独立保留，新 v5 重新建档。上一版 v5 配置和部署身份摘要保持一致。普通卸载重装保留状态，purge 仅删除已声明状态。错误配置被就绪检查拒绝，旧数据和外部容器保持不变 | final-clean、old-final、after-prep-final、switched-final、old5、new5、modules-oci-*、persistence-final、health-fault、config-unchanged |

复查中已将证书下载处理移入 HTTP 的 common，补充反向依赖检查，修正共享镜像失效时角色列表仍显示就绪的问题。静态边界检查覆盖已知绑定和依赖写法，需结合代码审查及实际运行结果判断语义归属。

## 验证边界

HTTP 使用受控实验目标，BFD 使用虚拟机内回环端点。没有进行物理跨机、第三方设备互通或生产部署。打包工具提示宿主 libc6 路径重定向，已在目标发行版实装验证。未恢复 Modbus 或其他已退役协议。未使用默认部署目标，未提交、推送或远程发布。旧包、原有历史归档及其校验资料保留。

两台临时虚拟机、密钥、独立演练副本、测试专用镜像和中间交付包已清理，见 [清理记录](.local/evidence/protocols-1718/cleanup)。
