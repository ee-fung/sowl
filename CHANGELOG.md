# Changelog

所有值得记录的变更都将记录在此文件中。

格式遵循[Keep a Changelog 1.1.0](https://keepachangelog.com/zh-CN/1.1.0/)，版本号遵循[语义化版本规范](https://semver.org/lang/zh-CN/)。

## [Unreleased]

## [0.1.0] - 2026-12-25

### Added

- 提供基于 sing-box 的 KernelSU TUN 透明代理模块，支持 DNS 分流、规则路由与本地 mixed 入站
- 提供 WebUI 管理界面，支持核心控制、状态与日志查看
- 提供看门狗自动守护，使用系统 iproute2 可靠读取移动网络路由表
- 支持核心更新与手动回滚

### Removed

- 移除单节点 urltest 出站，代理选择器直接使用 node-01

### Fixed

- 在没有全局 IPv6 默认接口时拒绝 IPv6 流量，避免流量泄漏
