# vpnhide-sukisu

[![Build](https://github.com/Sharl210/vpnhide-sukisu/actions/workflows/sukisu-build.yml/badge.svg)](https://github.com/Sharl210/vpnhide-sukisu/actions/workflows/sukisu-build.yml)
[![Release](https://img.shields.io/github/v/release/Sharl210/vpnhide-sukisu)](https://github.com/Sharl210/vpnhide-sukisu/releases/latest)
[![License](https://img.shields.io/badge/license-MIT-blue)](LICENSE)

[vpnhide](https://github.com/okhsunrog/vpnhide) 的 fork，让它在 **KernelSU / SukiSU 内建 KPM loader** 的设备上真正跑起来。

对选定应用隐藏 VPN 的存在。本 fork 只改适配层，不碰隐藏逻辑。

---

## 为什么需要这个 fork

上游 v1.3.1 只认两种 KernelPatch 运行时：

| 运行时 | 上游的探测方式 |
| --- | --- |
| KPatch-Next | `/data/adb/modules/KPatch-Next/bin/kpatch` |
| APatch / FolkPatch | `/data/adb/ap` + superkey |

SukiSU 把 KPM 支持**编进内核**，用 `ksud kpm` 管理模块，**从不安装 `kpatch` 这个二进制**。于是上游的探测全部落空：

```
/data/adb/vpnhide_kpm/load_status:
  loaded=0
  reason=activation_failed
  detail=kpatch CLI not found
```

App 概览页据此显示「内核尚未通过 KernelPatch 运行时打补丁」——可 `ksud kpm list` 里模块明明在跑，11 个内核 hook 全部装上了。

**这不是加载失败，是探测失败。**

## 修了什么

### 一、运行时探测

`crates/activator/src/kpm.rs`

`KpmClient` 增加第三个变体 `KsuBuiltin`，走 **KernelSU 自己的 extension ioctl**：

```c
ioctl(fd, _IOC(RW, 'K', 300, 32),
      &ksu_extension_cmd{ id = 0 /* KPM */, op = 3 /* IO */,
                          api_version = 2, user_ptr = &ksu_kpm_cmd });
```

**不是 `syscall(45)`。** 那是 KernelPatch 的 null-key supercall，KernelSU 不用它。设备符号表能直接看出来：

```
ksu_supercall_handle_ioctl
ksu_supercalls_exit
```

没有任何 `kp_*` / `kf_*` 符号。

驱动的 fd 按 `ksud` 的方式取：扫 `/proc/self/fd` 找 `anon_inode:[ksu_driver]` 或 `anon_inode:[ksu_driver_su]`；找不到就调 `reboot(0xDEADBEEF, 0xCAFEBABE, 0, &fd)` 让驱动给一个。

| op | 值 | 参数 |
| --- | --- | --- |
| `LOAD` | 1 | `arg1`=path, `arg2`=args（**没有 name 参数**） |
| `NUM` | 3 | 无 |
| `LIST` | 4 | `(buf, len)` |
| `INFO` | 5 | `(name, buf)` |
| `CONTROL` | 6 | `(name, argv)` |
| `CONTROL_OUT` | 11 | `(name, ksu_kpm_control_out_cmd*)` |

`detect_outcome()` 的探测顺序也改了：**先找驱动 fd，再找 `kpatch` CLI**。上游顺序相反，健康的 KernelSU 设备会先撞上 `kpatch CLI not found`。

返回值语义：**ctl0 的 READ 返回的是回复字节数，不是状态码**，所以正数 rc 是成功；只有负数才是错误。写配置则相反（`rc == 0` 成功）。

### 二、安装注册

`kmod/kpm/module/customize.sh`

上游只把文件拷进模块目录，**不碰 `/data/adb/kpm/manifest.json`**。KPatch-Next 自己扫目录，所以没问题；SukiSU 只加载 manifest 里登记过的——刷完 zip 重启，模块永远不会被加载。

修复是加一步：

```sh
KSUD="/data/adb/ksud"
if [ -x "$KSUD" ]; then
    "$KSUD" kpm install "$MODPATH/vpnhide.kpm" >/dev/null 2>&1
fi
```

判据用 `$KSUD` 这个二进制在不在，而不是 `/data/adb/kpm` 目录在不在——后者可能是旧运行时留下的残骸，据此判定「已注册」会得到假阳性。

## 真机实测

`ksuprobe.c`（静态编译，root 下直接跑）验证了整套 ABI：

```
== fd discovery ==
  inherited fd: -1
  install-fallback fd: 3 (errno=-)

== KPM NUM ==       rc=4
== KPM LIST ==      rc=36  list=[vpnhide @nixiang AppPrivacy PathHide]
== KPM INFO ==      rc=0   name=vpnhide  load_source=file

== ctl0 status via CONTROL_OUT ==
  rc=68
  vpnhide 1 status
  backend 0x1
  kver 0x60c45
  hooks 0x20003ff
  error 0x0
```

`rc=68` 是回复字节数，`hooks 0x20003ff` 表示 11 个内核 hook 全部装上，`error 0x0` 表示模块内部无故障。

## 装什么

三个文件，其余一律不装：

```
vpnhide.apk          控制面板,必须
vpnhide-kpm.zip      原生层(KPM),安装时自动注册
vpnhide-ports.zip    端口隐藏(iptables)
```

### 为什么不装 `vpnhide-kmod-*.zip`

不是偏好,是数据:

```
上游 .ko vermagic:  6.12.76-4k-gae4e2f4f997e-dirty SMP preempt mod_unload modversions aarch64
测试机内核 vermagic: 6.12.69-android16-6-g5fd39602326e-ab16372235-4k
```

版本号就差（76 vs 69），行尾的 `modversions` 也是额外要求。`CONFIG_MODULE_FORCE_LOAD` 没开时 vermagic 校验无法跳过，`insmod` 直接 `Exec format error`。

而且 `.ko` 和 KPM **包装同一批内核函数，同时存在会冻结设备**。本仓库因此不提供 kmod 与 builtin 产物。

### 为什么不装 `vpnhide-zygisk.zip`

它在目标进程内做 libc inline hook。有内核级后端时不需要它，而那种痕迹正是本项目要避免的。

## 安装

1. 装 `vpnhide.apk`
2. 把 `vpnhide-kpm.zip` 和 `vpnhide-ports.zip` 一起装进 KernelSU / Magisk
3. LSPosed 里启用 **VPN Hide**，scope **只勾 System Framework**
4. 重启

第 3 步最容易做错：把目标 App 加进 scope，等于主动往它进程里插 hook，上游「Java 钩子挂在 system_server」的架构优势就没了。

## 验收

```sh
# 模块已加载
/data/adb/ksud kpm list | grep vpnhide

# 11 个内核 hook 全部装上
dmesg | grep 'vpnhide: KPM hooks installed'
# 期望: mask=0x20003ff filesystem_hiding=0 err=0

# 本 fork 的修复生效:不再报 kpatch CLI not found
cat /data/adb/vpnhide_kpm/load_status
# 期望: loaded=1
```

App 概览页的「原生后端」应显示**已启用**，不再是橙点。

## 构建

CI 只用 `.github/workflows/sukisu-build.yml`，推 `v*` tag 触发 Release。

本地构建需要 x86_64 宿主的 NDK（NDK 自带的 clang 是 x86_64 二进制，ARM64 上跑不了，所以手机上装不了）：

```sh
python3 kmod/kpm/build.py --out out/vpnhide-kpm.zip
python3 portshide/build-zip.py
cd lsposed && ./gradlew assembleRelease
```

**交叉验证必须针对 CI 的真实目标**，只看宿主平台会漏掉架构差异：

```sh
cargo check -p vpnhide_activator --target aarch64-linux-android
cargo check -p vpnhide_activator --target armv7-linux-androideabi
```

## 签名

本仓库提交了 `lsposed/release.jks` 和 `lsposed/keystore.properties`，所有 release 用同一张证书签名，保证可以直接覆盖升级（换密钥就得卸载重装，模块状态和目标列表全丢）。

这是自签名测试密钥，除本 App 自己的身份外没有价值。

## 已知上限

这些是上游 `docs/limits.md` 和 `README` 自己承认的缺口，不由本 fork 引入：

- `/proc/net/dev`、`/proc/net/udp`、`/proc/net/fib_trie` 内核层没 hook，依赖 SELinux 挡住普通 App
- 32 位 compat 进程的 `SIOCGIFCONF` 不收
- **服务端能看见出口 IP、DNS、RTT** —— 唯一解法是在 Clash/v2rayNG 里做分流，把目标 App 排除出隧道
- 检测不到 root、Zygisk provider、bootloader 状态

## 与上游同步

改动集中在两个文件，重放成本低：

```sh
git remote add upstream https://github.com/okhsunrog/vpnhide.git
git fetch upstream --tags
git checkout -b sync upstream/main
git cherry-pick <本仓库的适配提交>
```

`KpmClient` 的每个 `match` 都是穷尽式的，新增落点编译器会直接报 `non-exhaustive patterns`，漏不掉——这就是改动自带的检查清单。

详见 [MAINTENANCE.sukisu.md](MAINTENANCE.sukisu.md)，里面有完整的 ABI 记录、返回值语义和排障顺序。

---

## 致谢

### 上游项目

**[okhsunrog/vpnhide](https://github.com/okhsunrog/vpnhide)** — 本 fork 的全部隐藏逻辑都来自这里。原作者 okhsunrog 做了一件我认为是整个方案里最关键的事：

**把 Java 钩子挂在 `system_server` 而不是目标 App 进程里。** 数据在 Binder 层、进入目标进程之前就被过滤干净，所以防篡改检测找不到任何注入痕迹。同类模块（NoVPNDetect 等）在目标进程内挂 Xposed，遇到银行类 App 的注入检测就全部失效。这个架构决定比任何单点技巧都重要。

另外几个设计也值得记一笔：`data/interfaces.toml` 作为接口名匹配的单一真源、代码生成四种语言的匹配器并有 CI 校验；hook id 表 append-only，老版本 stats 不会被新版本误读；自带的 25 项诊断把「我以为生效了」变成可测量的东西。

- 仓库：<https://github.com/okhsunrog/vpnhide>
- 许可：MIT
- 本 fork 基线：tag [`v1.3.1`](https://github.com/okhsunrog/vpnhide/releases/tag/v1.3.1)（commit `de336b6`）

### KernelSU / SukiSU

**[SukiSU-Nova](https://github.com/SukiSU-Nova/SukiSU-Nova)**（原 SukiSU-Ultra）— KernelSU 的分支，把 KPM 支持编进了内核。本 fork 的 ABI 适配完全依据它的 `uapi/extension.h` 和 `userspace/ksud/src/kcalls.rs`。

适配过程中用到的具体细节：`KSU_IOCTL_EXTENSION` 的编码、`ksu_extension_cmd` / `ksu_kpm_cmd` 的结构、驱动 fd 的两种获取路径。

- 仓库：<https://github.com/SukiSU-Nova/SukiSU-Nova>

**[KernelSU](https://github.com/tiann/KernelSU)** — 上游，tiann 的作品。

### KernelPatch

**[bmax121/KernelPatch](https://github.com/bmax121/KernelPatch)** — KPM 模块机制的实现方。`.kpm` 的 section 布局、`KPM_INIT`/`KPM_CTL0`/`KPM_EXIT` 宏、hook 框架（`hook_wrap*` / `fp_hook_wrap*`）都出自这里，本 fork 的 KPM 部分完全依赖它。

- 仓库：<https://github.com/bmax121/KernelPatch>

**[KPatch-Next](https://github.com/KernelSU-Next/KPatch-Next-Module)** — 上游支持的另一条运行时路径，提供 `kpatch` CLI。本 fork 没改这条路径，只把它排在 KernelSU 检测之后。

### LSPosed

**[LSPosed](https://github.com/LSPosed/LSPosed)** — Java 层钩子依赖的框架。

### 验证工具

**[RKNHardering](https://github.com/xtclovver/RKNHardering)** — 12 项并行探针的检测器，用来交叉验收隐藏效果。上游声称全部干净，建议自己跑一遍再判断。

### 其他

本 fork 的 KPM 侧代码形态参考了 **[SukiSU-Nova/SukiSU_KernelPatch_patch](https://github.com/SukiSU-Nova/SukiSU_KernelPatch_patch)** 的 `kpms/path-hide`，那是同一个人在同一个生态里的另一个模块。

---

## 许可

MIT，与上游一致。原始代码版权归 okhsunrog；本 fork 只添加 KernelSU/SukiSU 适配层。
