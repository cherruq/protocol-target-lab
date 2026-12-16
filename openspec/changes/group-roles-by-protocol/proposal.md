# Proposal

## Why

同协议多角色需要就近复用库、组件、说明与镜像。原交付模型强制角色和镜像一一对应。

## What Changes

按协议归拢三个技术层。独占和共享镜像统一按逻辑身份构建和交付，资源清单仅接受 v3。配置保持 v5。

## Capabilities

### Modified Capabilities

- protocol-module-contract
  增加协议边界、共享依赖、交付与隔离契约。

## Impact

涉及 Rust、Web、Worker、离线包和部署工具。正式角色及调用接口不变。
