# 维护文档

本 fork 与上游的关系、改动的确切位置、以及上游更新后怎么重放。

## 基线

```
上游仓库   https://github.com/okhsunrog/vpnhide
基线 tag   v1.3.1  (commit de336b6, 2026-10-12)
上游许可   MIT
```

本 fork **不跟随 main 分支**。main 上正在做 2.0 重构（`vpnhide-core.zip` 统一包、自选后端、自动维护），作者自己标注「переработка 2.0 ещё продолжается，自动维护和设备验收未完成」。设备上装的是 v1.3.1 的独立 zip 方案，所以基线锁在 v1.3.1。

要跟到 main，必须先确认 2.0 的 core 是否已支持 `ksud kpm`，否则等于用未完工版本替换一个已验证可用的版本。

## 改动清单

本 fork 改动的源码文件只有两个，其余都是新增文档与 CI：

**文件一**：`crates/activator/src/kpm.rs`

| 位置 | 改动 |
| --- | --- |
| `enum KpmClient` | 增加 `KsuBuiltin` 变体 |
| `detect_outcome()` | KSU 探测**提前**到 `find_kpatch()` 之前 |
| `list_contains()` | 增加 `KsuBuiltin` 分支 |
| `load()` | 增加 `KsuBuiltin` 分支 |
| `configure_once()` | 增加 `KsuBuiltin` 分支 |
| `ctl0_read_raw()` | 增加 `KsuBuiltin` 分支 |
| 文件末尾 | 新增 KSU supercall 辅助层约 140 行 |

**第二个被修改的文件**：`kmod/kpm/module/customize.sh` —— 安装时向 KernelSU/SukiSU 的 manifest 注册 KPM（见下节）

**新增文件**：`.github/workflows/sukisu-build.yml`（fork 专用构建）、`README.md`（fork 版）、`MAINTENANCE.sukisu.md`（本文件）、`tools/ksuprobe.c`（ABI 探针，见下）

**依赖变更**：`crates/activator/Cargo.toml` 增加 `libc = "0.2"` —— KernelSU 路径要走 `ioctl(2)` 和 `reboot(2)`，`c_long`/`RawFd` 都得有真实定义，不能只靠现有句柄。

**未修改**：内核态 KPM 代码（`kmod/kpm/vpnhide_kpm.c`）、协议层、LSPosed、Zygisk、APK。适配完全发生在用户态的 activator 里。

## 第二处缺陷：zip 不负责注册

这是比 `kpatch` 探测更隐蔽的一处。上游 `customize.sh` 只做这些事：

```sh
set_perm "$MODPATH/activator" 0 0 0755
set_perm "$MODPATH/vpnhide.kpm" 0 0 0644
```

**它不碰 `/data/adb/kpm/manifest.json`。** 这对 KPatch-Next 成立——那个运行时自己扫描模块目录。但 SukiSU 的 loader **只从 `/data/adb/kpm` 加载，且只加载 manifest 里登记过的**。所以在 SukiSU 上刷完 zip：

- 文件进了 `/data/adb/modules/vpnhide_kpm/`
- `/data/adb/kpm/vpnhide.kpm` 不存在
- manifest 里没有条目
- 重启后 loader 根本不会去看它

模块永远不会加载，而 App 只会显示「KPM 已安装，未启用」。

实测确认 `ksud kpm install <path>` 会同时完成两件事——复制到 `/data/adb/kpm/`、追加 manifest 条目（`id` 取自 KPM 内部 `get_module_info` 的名字，本例为 `vpnhide`）。所以修复就是在 `customize.sh` 里加一步：

```sh
KSUD="/data/adb/ksud"
if [ -x "$KSUD" ]; then
    "$KSUD" kpm install "$MODPATH/vpnhide.kpm" >/dev/null 2>&1
fi
```

**判据选择**：用 `$KSUD` 这个管理器二进制判断，而不是判断 `/data/adb/kpm` 目录是否存在。后者可能是上一个运行时留下的残骸，据此判定「已注册」会得到假阳性。

`ksud kpm install` 对同名模块是幂等的（重复执行不新增条目），所以升级时不需要先卸载。

## 关键 ABI（真机实测，不是抄文档）

前两版都栽在"照着别的运行时写"上。这里记的是**在当前设备上跑通的那一套**。

### 入口

```
ioctl(fd, KSU_IOCTL_EXTENSION, &ksu_extension_cmd)
```

`KSU_IOCTL_EXTENSION = _IOC(_IOC_READ|_IOC_WRITE, 'K', 300, 32) = 0xc0204b2c`

```c
struct ksu_extension_cmd {                    // 32 字节
    u32 id;           // KPM = 0
    u32 op;           // KSU_EXTENSION_IO = 3
    u32 supported;    // out
    u32 api_version;  // 2
    u64 value;
    u64 user_ptr;     // -> ksu_kpm_cmd
};
struct ksu_kpm_cmd { u64 control_code, arg1, arg2, result_code; };
```

**不是** `syscall(45)`。那是 KernelPatch 的 null-key supercall（KPatch-Next / APatch 用），KernelSU 走自己的 ioctl。设备符号表能直接看出来：

```
ksu_supercall_handle_ioctl
ksu_supercalls_exit
```

### fd 从哪来

按 `ksud` 的做法：先扫 `/proc/self/fd`，读 link 找 `anon_inode:[ksu_driver]` 或 `anon_inode:[ksu_driver_su]`；找不到就调 `syscall(SYS_reboot, 0xDEADBEEF, 0xCAFEBABE, 0, &fd)` 让驱动给一个。实测 fallback 有效：

```
inherited fd: -1
install-fallback fd: 3 (errno=-)
```

### op 表

| op | 值 | 参数 |
| --- | --- | --- |
| LOAD | 1 | `arg1`=path, `arg2`=args 或 NULL。**没有 name 参数** |
| UNLOAD | 2 | `arg1`=name |
| NUM | 3 | 无 → 返回模块数 |
| LIST | 4 | `arg1`=buf, `arg2`=len |
| INFO | 5 | `arg1`=name → `arg2`=buf |
| CONTROL | 6 | `arg1`=name, `arg2`=argv |
| CONTROL_OUT | 11 | `arg1`=name, `arg2` -> `ksu_kpm_control_out_cmd` |

`ksu_kpm_control_out_cmd { u64 args, out, outlen; }` —— 三个都是用户指针/长度。

### 实测输出

```
KPM NUM   rc=4
KPM LIST  [vpnhide @nixiang AppPrivacy PathHide]
KPM INFO  name=vpnhide  load_source=file
ctl0 status rc=68
  backend 0x1
  kver 0x60c45
  hooks 0x20003ff
  error 0x0
```

`rc=68` 是回复字节数不是状态码，`error 0x0` 说明模块内部无故障。

## 返回值语义——最容易写错的地方

**ctl0 的 READ 返回的是回复字节数，不是状态码。** 上游在同一文件里对此有明确注释（`run_kpatch_kpm_ctl0_read_raw`）：

> The kpatch CLI prints the reply to stdout and exits with the supercall's return value — for a READ that is the reply BYTE COUNT (e.g. 64), NOT 0. So a non-zero exit is the normal success case here; treating it as failure dropped every status/stats read.

所以本 fork 的 `ksu_kpm_ctl0_read_raw` 是：

```rust
if rc < 0 { return Err(...); }          // 负数才是错误
let len = (rc as usize).min(out.len()); // 正数 = 有效字节数
```

而**写配置**（`ksu_kpm_ctl0_config`）是另一套语义：`rc == 0` 才是成功，负数表示 KPM 自己的故障码（`-2` busy、`-1` 格式错误，见 `vpnhide_kpm.c` 的 `apply_config`）。

这两者不能写成同一个判断。

## 握手失败的判别

没有 supercall 的内核不会返回错误码 `ENOSYS`，而是返回负值且 `errno == EFAULT`。所以：

```rust
if hello == 0x20262026  { 存在 }
if hello < 0 && EFAULT   { 不存在, 正常降级 }
otherwise                { 报错, 不猜测 }
```

把「不存在」和「坏掉」区分开，是为了让非 SukiSU 设备仍能回落到 `kpatch` CLI 路径，而不是被一个误报卡死。

## 上游更新后怎么重放

```sh
git remote add upstream https://github.com/okhsunrog/vpnhide.git
git fetch upstream --tags
git checkout -b sync upstream/main      # 或下一个 tag
git cherry-pick <适配提交>
cargo check -p vpnhide_activator
cargo test  -p vpnhide_activator
```

`KpmClient` 的每个 `match` 都是穷尽式的，新增落点编译器会直接报 `non-exhaustive patterns`，漏不掉。这是本次改动自带的检查清单。

改动量保持在一个文件内，就是为了让 cherry-pick 冲突面尽可能小。**不要**顺手改协议层或内核态代码——那些属于上游的演进方向，改了以后每次同步都要重新解冲突。

## 签名密钥

`lsposed/release.jks` 与 `lsposed/keystore.properties` **提交在本仓库里**，口令明文写在 properties 中。

理由只有一个：**签名必须跨版本一致**。每次构建生成新密钥的话，Android 会拒绝原地升级，用户必须卸载重装，模块状态和目标列表全部丢失。

这是个自签名的测试密钥，除本 App 自己的身份外没有任何价值，所以不拆成 secret + 本地文件两套，也不用 `.gitignore` 挡住。上游把这两个文件排除，是因为上游有自己的正式发布密钥；本 fork 不需要延续那个做法。

指纹（换密钥后必须更新这里）：

```
SHA256 E0:22:45:AB:24:CA:C3:1D:8C:E6:E8:D2:BB:1A:5B:83:14:8E:A5:ED:E9:DE:C6:BC:76:D7:B0:1A:D2:DC:40:6B
```

`.gitignore` 里加了 `!lsposed/release.jks` 和 `!lsposed/keystore.properties` 两条例外，其余 keystore 材料仍按上游规则忽略。

换密钥的代价：所有已安装用户必须卸载重装一次。除非密钥丢失，否则不要换。


## 构建

本地（需要 x86_64 宿主的 NDK，手机上跑不了，因为 NDK 的 clang 是 x86_64 二进制）：

```sh
python3 kmod/kpm/build.py --out out/vpnhide-kpm.zip
python3 portshide/build-zip.py && cp portshide/vpnhide-ports.zip out/
cd lsposed && ./gradlew assembleRelease
```

CI 走 `.github/workflows/sukisu-build.yml`，推 `v*` tag 触发 Release。

**只出三个产物**：`vpnhide.apk`、`vpnhide-kpm.zip`、`vpnhide-ports.zip` + `SHA256SUMS`。不出 kmod（vermagic 不匹配且与 KPM 互斥）、不出 builtin（需刷内核）、不出 zygisk（目标进程内留痕）。

## 已知上限

上游 `docs/limits.md` 与 `README.md` 承认的缺口，不因本 fork 而改变：

- `/proc/net/dev`、`/proc/net/udp`、`/proc/net/fib_trie`：内核层无 hook，依赖 SELinux 拦截普通 App
- 32 位 compat 进程的 `SIOCGIFCONF`：不收
- 服务端侧（出口 IP、DNS、RTT）：客户端模块无能为力，只能靠 VPN 客户端分流
- root / Zygisk provider / bootloader：不在隐藏范围

`interfaces.toml` 的误伤问题已实测排除：对目标设备全部 30 个网卡逐个跑匹配，`tunl0`/`gre0`/`gretap0` 有显式 exclude，`erspan`/`sit`/`ip6tnl`/`ip6gre`/`vti` 不在 `[[vpn]]` 列表里，`if<digits>` 规则显式排除 `ifb<N>`。零误伤。

## ABI 探针（tools/ksuprobe.c）

改动 KernelSU 适配层时，**先在设备上跑这个，再改 Rust**。上一版就是因为跳过这步、照着别的运行时写，连续错了两轮。

```sh
aarch64-linux-gnu-gcc -O2 -static -o ksuprobe tools/ksuprobe.c
adb push ksuprobe /data/local/tmp/ && adb shell chmod 755 /data/local/tmp/ksuprobe
adb shell /data/local/tmp/ksuprobe
```

它是**只读**的：只调 NUM / LIST / INFO / ctl0 status，不改配置、不装模块。

为什么用 GNU gcc 而不是 NDK clang：NDK 自带的 clang 是 x86_64 二进制，在 ARM64 设备或 proot 里跑不了（`Exec format error`）。探针只依赖 syscall 和 ioctl，静态链接的 GNU 产物在 Android 上一样能跑。

期望输出见上面「真机实测」一节。若 `install-fallback fd` 为负，说明驱动没响应，问题在运行时不在这层代码。

## 排障顺序

按这个顺序查，别跳步：

1. `ksud kpm list | grep vpnhide` —— 模块在不在
2. `dmesg | grep 'vpnhide: KPM hooks installed'` —— hook 装没装，看 `err=` 和 `mask=`
3. `cat /data/adb/vpnhide_kpm/load_status` —— activator 认为加载成没成；本 fork 修的就是这个文件的 `detail=kpatch CLI not found`
4. `dmesg | grep vpnhide` 全文 —— ctl0 配置是否被拒（`-1` 格式错、`-2` busy）
5. App 概览页的诊断卡片 —— 25 项自检

第 1、2 步成功而第 3 步失败，就是本次修复针对的形态：模块好着，探测器瞎了。
