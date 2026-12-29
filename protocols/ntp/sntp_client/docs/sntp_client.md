# SNTP Client (`sntp_client`)

基于 `ntplib 0.4.0` 的主动有限次 RFC 4330 SNTP 客户端，支持 SNTP v3 / v4（默认 v4，默认目标 UDP 端口 `123`）。

- 每次提交运行独立一次性 `--read-only --cap-drop=ALL --ipc=private --user 65532:65532` 容器，严格校验 RFC 4330 单播响应字段（`mode == 4`、Originate 时间戳匹配、`1 <= stratum <= 15`、非零 Transmit 时间戳）。
- 支持单次或有限次批测（`count: 1..=100`，`interval_ms: 0..=5000`，`timeout_ms: 200..=15000` 单一总超时预算）。
- 最近一次表单参数持久化至私有状态文件 `sntp_client.json`。
- 共享镜像说明见 [ntp_common.md](../../common/docs/ntp_common.md)。
