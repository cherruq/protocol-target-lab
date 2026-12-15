# 协议角色模块实施与验收记录

2026-12-15，分支 `refactor/protocol-role-modules`，基线 `73d0601`。在原有未提交修改上继续实施。当前结果留在工作树，包含新文件和大量预期删除，尚未提交、推送或对外发布。本轮仅在新建的两台 Ubuntu 24.04.5 LTS amd64 临时机部署，未使用默认部署目标。

[原始设计](openspec/changes/archive/2026-12-15-introduce-protocol-role-modules/design.md) · [任务 15/15](openspec/changes/archive/2026-12-15-introduce-protocol-role-modules/tasks.md) · [接入指南](docs/role-development.md) · [CLI](docs/cli.md)

## 设计落地

- 按技术层划分 framework、shared、roles，每层按角色组织。后端静态装配见 [roles/mod.rs](backend/src/roles/mod.rs)，前端入口见 [pages.ts](frontend/src/pages.ts)。公开 ID 统一为 http_server、http_client、bfd_peer。身份、页面、帮助和调用处理器构成基本契约。受管服务使用独立的强类型配置与验证分派，普通角色可以省略这些能力。
- Web 与 CLI 使用相同 JSON 调用，区分派发前错误、业务拒绝、受理、返回和结果未知。超时不自动重投。日志通过有界快照和 SSE 只读跟随。测试角色 test_counter 只在单独的测试构建中启用。
- HTTP Server 与 BFD Peer 区分草稿、保存值、生效值和来源绑定的验证报告。清理前核实部署、角色、用途和容器身份。HTTP Server 内置验证与 HTTP Client 请求任务隔离。BFD 只管理 A 端。
- HTTP Client 由独立的 plab-http-client-worker 执行。一次受理使用一个容器串行发送，按任务类型查看和停止。管理器不代发，保存最近受理的非敏感表单，重启不恢复在途请求。镜像中没有管理器或 plabctl。
- 旧路由、旧业务命令、迁移读取和未发布角色已退出运行、构建和发布范围。换版先准备包和镜像，再正常卸载、安装和验证。使用独立配置与数据目录。无自动回退或旧数据导入。后续重建其他角色可查阅基线 Git 历史。
- 已同步模块契约、角色目录和 HTTP Client 规范，退役 ARP 工作区，保留 BFD 现行规范。spec-driven 变更归档前 5 项、归档后 4 项严格校验通过。

## 目录和标识收敛

- [产品清单](roles/product.json) 区分发布与测试。后端、前端和交付内容分别位于 `backend/src/roles/{role_id}/`、`frontend/src/roles/{role_id}/`、`roles/{role_id}/`。单角色的 CSS 和前端测试随页面维护，Rust 测试与实现同目录。共享说明 67 条、角色说明 161 条，由管理器汇总后供 Web 和 CLI 使用。
- [交付检查](scripts/roles.py) 校验小写 snake_case、三层目录、注册和页面绑定、构建输入、镜像能力、文档链接与测试集合。角色清单列出镜像依赖和交付文件。生产包和部署预检都核对二进制内嵌清单。未引入运行时插件或业务代码生成。
- 目录、状态、帮助、配置、URL 参数均采用 `role_id`，容器角色标签使用相同值。旧链接或未知角色不会自动跳转到其他服务。协议、角色类别、实例 ID、镜像名和二进制名各自独立。旧 ID 无别名、双写或自动转换。
- 配置文档升级至版本 5。新配置和部署身份位于 `/etc/protocol-target-lab-roles` 和 `/var/lib/protocol-target-lab-roles`。旧目录原样保留。离线资源清单版本为 2，导入前检查角色、镜像、归档名和摘要。
- 现行 OpenSpec 和开发指南已更新，历史归档与本轮开始前的摘要一致。

## 三目录复审

本轮从已有的 192 个源文件与交接资料开始核对，按工作树快照复验。生产角色与测试角色沿用同一组边界，无专属实现豁免。静态检查覆盖常见依赖、单角色 CSS 选择器和声明错误，新增业务语义仍需审查代码与实际行为。

| 范围 | 归属与保留原因 |
| --- | --- |
| Rust | 各角色拥有实例默认值、字段校验、补丁、启动参数、来源检查、验证上限和结果解释。roles/config.rs 与 roles/verification.rs 保留枚举和直接转发。model.rs 计算通用配置指纹，testing.rs 负责调度、超时执行与清理，shared/verification_client.rs 供两个受管角色显式调用 |
| 运行与清理 | roles/mod.rs 装配类型与调用初始化、刷新和停止。角色内定义私有状态，管理器、首次初始化残留检查和打包生成的 postrm 使用同一份声明。移除保留数据，purge 只删指定文件，未知文件保留 |
| Web | pages.ts 登记页面，product.ts 指定默认入口。共用验证轮询负责请求去重、会话变化和来源过滤。请求参数、结果解释、单角色样式、断言跟随角色。复查发现并移走 HTTP 布局和 BFD 生效配置样式，移除重复提交锁，最终包重新跑全套场景 |
| 交付与测试 | 角色清单提供镜像、依赖、资源和测试入口。Cargo 只装配二进制入口。通用构建工具、共享材料和产品验收留在目录外。角色说明、操作示例、矩阵、浏览器断言和 smoke 场景均随角色维护。public-tests 负责静态绑定、调用、跨入口共享、错误路由与资源归属验证 |

首次抓取时两版处在不同的 Docker 探测阶段。使用同一无 Docker 环境，待初始检查完成后再比较，归一化临时路径与动态身份。发布目录、schema、说明、请求示例、默认配置和指纹快照逐字节相同。保留原采样 contract-before、contract-after 和稳定样本 stable-before、stable-after。

独立副本只修改 HTTP Server 验证模块、说明和角色清单。Rust 测试确认验证时限由 45 秒改为 47 秒，管理器返回修改后的文案与新镜像引用，DEB 默认值同步，旧默认值被拒，环境变量优先。副本已清理，演练值未进入交付物。见 drill-log、drill-snapshot、override。

## 复审修正

| 问题 | 修正与验证 |
| --- | --- |
| 停止后接入信息沿用旧地址，Web 还会反复读取连接信息 | 停止时显示下次启动配置，运行时显示生效快照。实际从 HTTPS 停机切换至保存的 HTTP 地址，Web 与 CLI 一致，旧快照不变，两次轮询没有额外读取。见 endpoint-result、saved-endpoint.png |
| 保存后目录刷新失败可能使编辑器退回旧值 | 编辑器保留本地内容直到目录同步。浏览器用例阻断刷新后再恢复，验证草稿、跨页面切换与断开恢复 |
| 写入最终操作结果失败时仍显示执行中 | 结束等待，报告结果未确认，管理器进入只读状态。配置缺少归属标记、仅剩旧请求表单、容器标签相互矛盾时均拒绝自动接管 |
| CLI 重新序列化输入会丢弃重复字段，浏览器可能跟随重定向重发 | CLI 保留原始 JSON 字节，重复操作字段由公共网关拒绝。浏览器禁止自动跟随重定向，无有效回执时保留结果未知语义 |
| 执行镜像同名但能力错误，可能卸载后才报错 | 管理器、部署预检和离线导出共用角色清单中的 image.labels。临时机上用旧 HTTP Server 镜像冒充同名 HTTP Client 镜像，验证旧服务继续运行，随后正常换版 |
| HTTP Client 编辑期间仍可能复用已提交的敏感头 | 请求受理后清除已发送且未再编辑的敏感头，保留新草稿。执行器停止与管理器异常退出测试均核查任务容器清理 |

## 交付物

- [Ubuntu 24.04 amd64 DEB](dist/protocol-target-lab_0.24.0+git.snapshot.20261215164300.73d0601.dirty_amd64.deb) 与[摘要](dist/protocol-target-lab_0.24.0+git.snapshot.20261215164300.73d0601.dirty_amd64.deb.sha256)。包 SHA-256 为 `4c5e5d0f5f1ba249347a611e3d43205a3473287f1592ae9ab88328f5cd86b036`。
- [离线镜像清单](dist/role-assets-164300/manifest.json) 及同目录三个 tar。HTTP Server 0.5.0、HTTP Client 0.2.0、BFD 0.1.0。已通过 plabctl assets import 导入和校验。离线交付需携带整个目录和 DEB。不要打包整个 dist，里面还有用户之前的其他版本。
- [本地证据](.local/evidence/boundaries-1643/acceptance) 与交付物在 Git 忽略目录。下表路径相对于 `.local/evidence/boundaries-1643/`。上轮 .local/evidence/modules-20261215-151243/before 记录首次施工前的差异与未跟踪文件，供本机复核。仓库根目录及前后端的 AGENTS.md 为本地忽略文件，已同步指引。

## 验收结果

| 范围 | 结果 | 证据 |
| --- | --- | --- |
| 构建与依赖 | make verify-deps、make test、离线原生与 Ubuntu 构建、三个镜像、DEB 均通过。边界 7、HTTP 10、BFD 22、Web 33、Rust 默认与测试特性各 52 项通过。许可清单 128 个组件、94 份去重文本 | verify、test、test-role、offline、ubuntu、images、pkg、lints、lints-test-role |
| 接入契约 | 第四角色在 Docker 缺失时由两个浏览器上下文及 CLI 共享状态。生产目录、帮助、schema、无 Docker、容器归属、请求执行器和生命周期测试通过 | module、public-tests、final-image-check、deb-contents-final、inventory |
| 干净安装和换版 | 最终 DEB 在干净状态及 73d0601、版本 4 两种旧版环境中均通过。两机管理器与本地二进制同摘要，仅三角色。旧配置、归属标记与外部容器保持不变。版本 4 保留保存值 312，新部署独立生成身份并使用默认值 64 | final-clean、final-switch、switch-modules-oci、modules-oci-old、modules-oci-new、fresh-after-modules-oci、pkg-check1、pkg-check2 |
| 失败与持久化 | 同名错误镜像在卸载前被拒绝，旧进程 PID 不变。将版本 4 配置放入新版目录时即使 systemd active 仍判部署失败，旧文件不变。重启后保存长度 192、生效长度 96。普通卸载重装保留表单，purge 后身份更新、表单清空。外部容器仍在运行 | prep-final-fail、after-prep-final、old-final、switched-final、check-failed-switch、health-fault、config-unchanged、persistence-final |
| 清单与打包 | 在独立副本中验证 12 项错误绑定、缺件或测试角色混入被拦截。4 类无效归档在加载前被拒。前后镜像标签和包内路径权限一致。50 个来源文件和三个镜像归档摘要通过。两台机器均已安装最终包 | inventory、before-labels、after-labels、before-package、deb-contents-final、generated-postrm、assets、asset-import |
| HTTP Server | 独立 smoke 57 项检查通过，未知场景被拒。HTTP 固定长度与 HTTPS 随机长度各 27 组，包含七种方法、三种普通路径与固定场景。实测验证中停掉源容器判失败并清理，另有同配置换 ID 单测 | final-http_server、matrix-final、source-change-final、smoke、smoke-negative |
| BFD Peer | normal、poll、quiet、wrong-your、ttl254、short 各验证两个独立 epoch。合计两角色 60 份报告、208 个检查，全部通过并确认清理 | final-bfd_peer、matrix-final、acceptance.py |
| 浏览器与 CLI | 1440、390、320 像素下九组页面无横向溢出，BFD 宽屏并列、窄屏堆叠。双击一次提交，两角色日志断开不停止服务。Web 请求 8 次，CLI 在第 4 次停止，执行端与服务端均观察到 4 次。新草稿未覆盖在途参数 | package-pages、package-flows、各页面 PNG、两个 .sse、stopped.json |
| 规范和收尾 | 全部任务完成，上轮已逐条比对增量规范，本轮复查现行规范。临时机已注销并删除，专用密钥、临时测试构建和中间包已清理 | specs、temporary-vms-after、SHA256SUMS |

## 隔离复测

first-pass 保留首次验证结果。第一次安装使用全新 Ubuntu 环境。复测前，第二台机器上移走了故障注入用的配置副本，但部署标记仍在，卸载的 stop-all 因缺少身份依据停止。核对部署 ID 后，恢复该临时机自己生成的版本 5 配置才继续卸载。见 reinstall-log、reset2。第一次安装的包已由最终包替代。第一台在清除原部署的配置、私有状态与身份后验证最终包干净安装，第二台重装基线后再次验证两种换版。历史目录和外部容器均经比对。

## 验收边界

BFD 使用临时机内受控回环两端，未验证跨物理主机或第三方设备互通。HTTP 使用受控实验目标。dpkg-shlibdeps 提示宿主 libc6 路径重定向，三个安装场景均已实测运行。源码级测试、部署测试与生产发布分别记录，本次没有生产发布。
