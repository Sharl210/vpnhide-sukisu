# vpnhide-sukisu

[vpnhide](https://github.com/okhsunrog/vpnhide) 的 fork，让它在 **KernelSU / SukiSU 内建 KPM loader** 的设备上真正可用。

上游 v1.3.1 只认三种 KernelPatch 运行时：

| 运行时 | 上游怎么找 |
| --- | --- |
| KPatch-Next 模块 | `/data/adb/modules/KPatch-Next/bin/kpatch` |
| KPatch-Next（旧目录名） | `/data/adb/modules/kpatch-next/bin/kpatch` |
| APatch / FolkPatch | `/data/adb/ap` + superkey |

SukiSU 把 KernelPatch 的 KPM 支持**编进内核**，用 `ksud kpm` 管理模块，**从不安装 `kpatch` 这个二进制**。于是上游的探测全部落空，`activator` 写下：

```
loaded=0
reason=activation_failed
detail=kpatch CLI not found
```

App 概览页据此显示「内核尚未通过 KernelPatch 运行时打补丁」——而 `ksud kpm list` 里模块明明已经在跑、11 个内核 hook 全部装上了。**这不是加载失败，是探测失败。**

## 两处缺陷

### 一、运行时探测：只认 `kpatch`，不认 `ksud kpm`

`crates/activator/src/kpm.rs`，新增约 200 行。

`KpmClient` 增加第三个变体 `KsuBuiltin`，走 **KernelSU 自己的 extension ioctl**：

```
ioctl(fd, _IOC(RW,'K',300,32), &ksu_extension_cmd{ id=0(KPM), op=3(IO), user_ptr->ksu_kpm_cmd })
```

不是 `syscall(45)` —— 那是 KernelPatch 的 supercall，KernelSU 不用它。设备符号表里只有 `ksu_supercall_handle_ioctl`，没有 `kp_`/`kf_` 符号。

驱动的 fd 按 `ksud` 的方式取：扫 `/proc/self/fd` 找 `anon_inode:[ksu_driver]`，找不到就让 `reboot(0xDEADBEEF, 0xCAFEBABE, 0, &fd)` 给一个。

| op | 值 | 参数 |
| --- | --- | --- |
| LOAD | 1 | `arg1`=path, `arg2`=args |
| NUM | 3 | 无 |
| LIST | 4 | `(buf, len)` |
| INFO | 5 | `(name, buf)` |
| CONTROL_OUT | 11 | `(name, ksu_kpm_control_out_cmd*)` |

`detect_outcome()` 顺序也改了：**先找驱动 fd，再找 `kpatch` CLI**。上游顺序相反，健康的 KernelSU 设备会先撞上「kpatch CLI not found」。

返回值语义：**ctl0 READ 返回回复字节数而不是状态码**，正数 rc 是成功；只有负数才是错误。

真机实测（`ksuprobe`，静态编译，跑在设备上）：

```
KPM NUM   rc=4
KPM LIST  [vpnhide @nixiang AppPrivacy PathHide]
KPM INFO  name=vpnhide load_source=file
ctl0 status rc=68  → backend 0x1  hooks 0x20003ff  error 0x0
```

### 二、安装时没有注册

`kmod/kpm/module/customize.sh`。上游这个脚本只把文件放进模块目录，**不碰 `/data/adb/kpm/manifest.json`**。KPatch-Next 自己扫目录，所以没问题；SukiSU 只加载 manifest 里登记过的，于是刷完 zip 重启，模块永远不会被加载。

修复是加一步 `ksud kpm install $MODPATH/vpnhide.kpm`，它会复制文件并追加 manifest 条目。判据用 `/data/adb/ksud` 这个二进制在不在，而不是 `/data/adb/kpm` 目录在不在——后者可能是旧运行时留下的残骸。

## 装什么

三个文件，其余一律不装：

```
vpnhide.apk          控制面板,必须
vpnhide-kpm.zip      原生层(KPM)
vpnhide-ports.zip    端口隐藏(iptables)
```

**不要装 `vpnhide-kmod-*.zip`。** 原因不是偏好，是数据：

```
上游 .ko vermagic:   6.12.76-4k-gae4e2f4f997e-dirty SMP preempt mod_unload modversions aarch64
你的内核 vermagic:    6.12.69-android16-6-g5fd39602326e-ab16372235-4k
```

版本号就差（76 vs 69），行尾的 `modversions` 也是额外要求。`CONFIG_MODULE_FORCE_LOAD` 没开，vermagic 校验不能跳过，`insmod` 会直接 `Exec format error`。而且 `.ko` 和 KPM 包装同一批内核函数，**同时存在会冻结设备**。

**也不要装 `vpnhide-zygisk.zip`。** 它在目标进程内做 libc inline hook，正是本项目要避免的痕迹；有内核级后端时不需要它。

## 安装步骤

1. 装 `vpnhide.apk`
2. 把 `vpnhide-kpm.zip` 和 `vpnhide-ports.zip` 一起装进 KernelSU/Magisk
   （本 fork 的 `customize.sh` 会自动执行 `ksud kpm install` 完成注册；上游不会）
3. LSPosed 里启用 **VPN Hide**，scope **只勾 "System Framework"**
4. 重启

第 3 步最容易做错：把目标 App 加进 scope，等于主动往它进程里插 hook，上游那套「Java 钩子挂在 system_server」的架构优势就没了。

## 验收

```sh
# 模块在跑
/data/adb/ksud kpm list | grep vpnhide

# 11 个内核 hook 全部装上
dmesg | grep 'vpnhide: KPM hooks installed'
# 期望: mask=0x20003ff filesystem_hiding=0 err=0

# 本次改动生效:不再报 kpatch CLI not found
cat /data/adb/vpnhide_kpm/load_status
# 期望: loaded=1 (不再是 reason=activation_failed)
```

App 概览页「原生后端」应显示**已启用**，不再是橙点。

## 与上游同步

改动集中在一个文件、一个变体，重放成本低：

```sh
git remote add upstream https://github.com/okhsunrog/vpnhide.git
git fetch upstream --tags
git checkout -b sync upstream/main
git cherry-pick <本仓库的适配提交>
```

若 `KpmClient` 的 match 分支有增减，`cargo check` 会以 `non-exhaustive patterns` 直接报出漏掉的落点——编译器就是这次的检查清单。

## 上游没覆盖的部分

这些不是本 fork 引入的缺口，是上游自己 `docs/limits.md` 和 `README` 承认的：

- `/proc/net/dev`、`/proc/net/udp`、`/proc/net/fib_trie` 内核层没 hook（依赖 SELinux 挡住普通 App）
- 32 位 compat 进程的 `SIOCGIFCONF` 不收
- 服务端能看见出口 IP、DNS、RTT —— 唯一解法是在 Clash/v2rayNG 里做分流，把目标 App 排除出隧道
- 检测不到 root、Zygisk provider、bootloader 状态

## 签名

本仓库提交了 `lsposed/release.jks`，所有 release 都用同一张证书签名，保证可以直接覆盖升级。这是自签名测试密钥，没有保护价值。

## 许可

MIT，与上游一致。原始作者 okhsunrog；本 fork 只加 KSU/SukiSU 适配，不改变隐藏逻辑。
