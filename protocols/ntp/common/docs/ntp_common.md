# NTP / SNTP 协议共享运行时说明

NTP（RFC 5905）与 SNTP（RFC 4330）全部 4 个角色（`ntp_server`、`sntp_server`、`ntp_client`、`sntp_client`）共享单一离线运行时镜像 `protocol-target-lab/ntp:0.1.0`（环境变量 `PLAB_NTP_IMAGE`）。

## 离线组件与许可证

- **chrony 4.9**（GPL-2.0-only）：在独立构建镜像 `protocol-target-lab/ntp-build:4.9` 中由已校验 SHA-256 的官方源码归档离线编译，仅启用 IPv4 UDP 服务端最小特性集（`-CMDMON -REFCLOCK -RTC -PRIVDROP -SCFILTER -SIGND -NTS -READLINE -SECHASH -IPV6`），运行时不依赖任何额外动态库。
- **ntplib 0.4.0**（MIT）：纯 Python 依赖，使用 `requirements.lock` 哈希锁定 wheel 离线安装至 `/opt/deps`，用于内置验证客户端及主动请求客户端角色。

完整上游源码、wheel/sdist、许可证文本与构建食谱均随镜像打包在 `/usr/share/doc/protocol-target-lab-ntp/` 中。

## 安全与时钟隔离

- 服务端守护进程始终以 `chronyd -4 -d -x -U -f <chrony.conf>` 启动：
  - `-x` 明确禁止调整宿主机内核时钟，绝不需要 `CAP_SYS_TIME`。
  - `-d` 前台输出日志，不写宿主机 syslog。
  - `-U` 允许非特权端口以 `65532:65532` 无特权用户运行。
  - `cmdport 0` 且编译期关闭 `CMDMON`，不监听额外 UDP 323 控制端口。
- 当监听端口 `< 1024`（例如默认 UDP `123`）时，容器仅附加最小权限 `--cap-drop ALL --cap-add NET_BIND_SERVICE --ipc private`；端口 `>= 1024` 时以 `65532:65532` + `--cap-drop ALL` 运行。
- 主动客户端角色（`ntp_client`、`sntp_client`）每次提交启动一个 `--read-only --cap-drop=ALL --ipc=private --user 65532:65532` 一次性容器，任务结束、停止或异常退出时均确保回收容器，不留孤儿容器。

## 配置说明

- `bind_ip`：单播 IPv4 地址或 `0.0.0.0`。
- `port`：UDP 监听端口（默认 `123`，范围 `1..=65535`）。
- `stratum`：本地参考层数（`1..=15`，默认 `2`，映射到 `chrony` `local stratum <N>`）。
- `allow_cidr`：允许访问的 IPv4 CIDR 网段（默认 `0.0.0.0/0`，映射到 `chrony` `allow <cidr>`）；若探针地址或环回默认源地址 `127.0.0.1` 不在该网段内，配置生成层会自动补充对应的 `/32` 探针放行项以保证管理端健康探针与内置自检可用。
- `ratelimit_enabled`：默认 `false`（关闭限速以方便客户端批测与模糊测试）；设为 `true` 时启用 `ratelimit interval 1 burst 8`。
- 固定参考标识（只读元数据）：未修改的 `chronyd 4.9` 在 `local stratum` 模式下按 RFC 5905 固定输出本地参考 ID `127.127.1.1`（`0x7F7F0101`），在接入信息与验证报告中展示并校验。
