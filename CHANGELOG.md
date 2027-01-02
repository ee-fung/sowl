# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [0.2.0] - 2027-01-02

### Added

- 文字提示检查更新的结果

### Changed

- 全屏显示子页面
- 日志页不再显示限制提示
- 仅保留最近两份核心运行日志

### Fixed

- 修复更新检查和下载无法通过本地代理联网的问题
- 修复软重启后残留旧sowl进程的问题
- 修复设备重启后，核心在网络就绪前启动的问题
- 修复点击检查更新时重复提示的问题
- 修复核心启动失败时，日志中未正确记录错误信息的问题
- 修复点击检查更新后，悬停状态残留的问题

## [0.1.0] - 2026-12-31

### Added

- 基于sing-box的KernelSU透明代理模块
