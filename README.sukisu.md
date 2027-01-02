# vpnhide-sukisu

这是 [okhsunrog/vpnhide](https://github.com/okhsunrog/vpnhide) 的 SukiSU 适配分支。2.0 后，KPM 作为统一 `vpnhide_core` 的内置 payload 分发；本分支补上 SukiSU ext ABI2 的 KPM 加载和 ctl0 读写，让 Core 可以在 SukiSU 内置 KPM loader 上完成识别、加载和状态读取。

发布产物是上游统一格式：`vpnhide.apk`、`vpnhide-core.zip` 和 `vpnhide-core.descriptor.json`。不再发布旧 1.x 的独立 `vpnhide-kpm.zip`、`vpnhide-ports.zip` 或 Zygisk 包。

## 安装和验证

1. 安装 `vpnhide.apk`，打开应用并安装或更新 Core。
2. 在 SukiSU/KernelSU 管理器中确认统一 Core 模块已安装，按应用提示重启。
3. 重启后可检查：

```sh
su -c '/data/adb/ksud kpm list | grep vpnhide'
su -c 'dmesg | grep "vpnhide: KPM hooks installed"'
cat /data/adb/vpnhide_kpm/load_status
```

`ksud kpm list` 能看见模块、KPM hooks 已安装、Core 能读取状态，才算 SukiSU 适配链打通。

## 签名和候选发布

`lsposed/release.jks` 与 `lsposed/keystore.properties` 随本 fork 保存，用于保持固定签名并允许 Android 原地升级；CI 没有配置上游 secrets 时会使用这组测试身份。发布标签使用上游规定的 `v2.0.0-rc.N` 形式（候选项为预发布），由 CI 生成草稿 Release，核对 APK、Core ZIP 和签名描述文件后再发布。
