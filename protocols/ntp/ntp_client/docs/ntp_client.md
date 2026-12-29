# NTP Client (`ntp_client`)

基于 `ntplib 0.4.0` 的主动有限次 NTP 客户端，支持 NTP v2 / v3 / v4（默认 v4，默认目标 UDP 端口 `123`）。

- 每次提交运行独立一次性 `--read-only --cap-drop=ALL --ipc=private --user 65532:65532` 容器，正常完成、主动停止或异常中断时均彻底回收容器。
- 支持单次查询或有限次批测（`count: 1..=100`，`interval_ms: 0..=5000`，`timeout_ms: 200..=15000` 单一总超时预算）。
- 最近一次表单参数持久化至私有状态文件 `ntp_client.json`。
- 共享镜像说明见 [ntp_common.md](../../common/docs/ntp_common.md)。
