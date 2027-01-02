# SukiSU 适配维护说明

这个 fork 跟随 `okhsunrog/vpnhide` 的 2.0 统一 Core 架构。上游负责统一安装包、Konmi inventory、所有权判断和 Core 的加载流程；本 fork 只把 KernelSU/SukiSU 内置 KPM 的传输层接到 Core 的 `KpmClient` 接口上。

## 代码落点

- `crates/activator/src/kpm_inventory.rs`：保留上游的只读识别；只有确认是 SukiSU ext ABI2 时，才把 `native_suki_control` 标记为可用。普通 KernelSU、BakaSU 和 KernelPatch-Next 不会因此被误判。
- `crates/activator/src/ksu_kpm.rs`：SukiSU extension ioctl 的加载、列表、ctl0 配置和 ctl0 读取。`LOAD` 使用 Core 传入的实际 payload 路径，`CONTROL_OUT` 返回的字节数才被当作读取长度。
- `crates/activator/src/kpm.rs`：把上述传输接入 `CoreKpm` 的 probe、verify、load 和 configure 路径；不改变上游的单一所有权和一次性配置语义。
- `scripts/sukisu_android_keystore.py`：在本 fork 没有上游 CI secrets 时，使用仓库内固定测试签名身份。证书必须保持不变，保证安装包可原地升级。

2.0 的 KPM 是 `vpnhide_core` 的内置 payload，由统一 Core 管理；不再恢复已删除的独立 KPM `customize.sh` 注册脚本。SukiSU 的管理入口由原生扩展层提供，Core 继续负责安装、升级和冲突判断。

## 上游同步

先拉取 `okhsunrog/vpnhide` 的最新 `main`，保留本分支的两段适配，不要拿旧 fork 的孤立根提交直接合并。更新后至少在包含 Rust、Android NDK 和 Java 的 CI 镜像中运行 activation 相关 Rust 测试、统一 Core 打包和 APK 构建。

发布标签遵循上游的 `v2.0.0-rc.N` 规则；不要给候选版追加 `-sukisu` 后缀，否则 `artifact-model` 的发布校验和 APK `versionCode` 会失去一致语义。

## 边界

本地 Android 设备没有 Rust/Java/NDK，不能把本机缺工具误当成 CI 失败。最终验收以 GitHub Actions 构建、签名后 APK/Core 产物和公开 Release 为准；真机 `ksud kpm list` 与 dmesg 仍按旧版说明中的设备侧检查执行。
