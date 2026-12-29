# NTP Server (`ntp_server`)

标准 RFC 5905 NTPv4 托管服务端，基于离线源码编译的 `chrony 4.9`（`chronyd -4 -d -x -U`），默认 UDP 端口 `123`（可配置 `1..=65535`）。

- 始终启用 `-x` 禁用宿主机时钟调整，绝不需要 `CAP_SYS_TIME`。
- 禁用 `chronyc` 控制通道（`cmdport 0` 与编译期 `-CMDMON`），仅监听配置的单个 UDP NTP 端口。
- 内置验证客户端（`ntplib 0.4.0`）提供 `TIME_QUERY`、`VERSION_COMPAT`（NTP v2/v3/v4）、`PROTOCOL_EDGE`（8 字节截断报文容错恢复）与 `ALL`。
- 共享镜像与许可证说明见 [ntp_common.md](../../common/docs/ntp_common.md)。
