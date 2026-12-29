# SNTP Server (`sntp_server`)

轻量级 RFC 4330 SNTPv4 托管服务端，基于离线源码编译的 `chrony 4.9`（`chronyd -4 -d -x -U`，`cmdport 0`），以无状态 `local stratum` 响应单播模式 3 客户端查询为模式 4 服务端应答，默认 UDP 端口 `123`（可配置 `1..=65535`）。

- 绝不调整宿主机时钟（`-x`），无需 `CAP_SYS_TIME`。
- 内置验证客户端（`ntplib 0.4.0`）提供 `TIME_QUERY`（RFC 4330 单播字段与 Originate 回显校验）、`VERSION_COMPAT`（SNTP v3/v4）、`PROTOCOL_EDGE`（截断报文容错恢复）与 `ALL`。
- 共享镜像与许可证说明见 [ntp_common.md](../../common/docs/ntp_common.md)。
