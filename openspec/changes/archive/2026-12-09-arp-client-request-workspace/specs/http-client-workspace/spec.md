# HTTP Client 工作区变更规范

## ADDED Requirements

### Requirement: 请求参数与发送操作分隔

HTTP Client 的请求面板 SHALL 使用横线分隔请求参数和发送区。方法、目标、请求头、正文和应答超时属于请求参数，重复发送次数、间隔和发送操作属于发送区。

#### Scenario: 查看请求面板
- **WHEN** 用户打开 HTTP Client
- **THEN** 页面显示请求参数、横线、发送区，按该顺序排列
- **AND** 页面在请求面板下方显示现有结果，用户可按现有行为提交、查看和停止请求
