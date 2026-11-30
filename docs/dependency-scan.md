# 依赖项漏洞扫描报告（2026-12-01，G6 子项关闭）

## 1. 方法

- 依赖枚举：`mvn dependency:tree`（服务端 30 个 Maven 包，含传递依赖）+ `cargo tree`（muse-core、muse-client、desktop 合计 133 个 crates.io 包，去重后）→ `artifacts/java-dependency-tree.txt`、`artifacts/rust-dep-tree.txt`
- 漏洞数据源：**OSV API**（`api.osv.dev/v1/querybatch`，聚合 GitHub Security Advisories / OSS-Fuzz / 各生态数据库）。NVD（`services.nvd.nist.gov`）在本机网络不可达，OSV 数据覆盖等价且可达。
- 扫描脚本：`artifacts/dependency-scan.py`（可重复执行，每次依赖变更后应重跑）
- 首扫命中 2 个包 16 条通告（见 §2）；升级后复扫 **163 包全部清零**（见 §3）。

## 2. 首扫命中：jackson 2.20.0（16 条通告，本报告最关键发现）

| CVE | 严重度 | 概要 | 与本项目的相关性 |
|-----|--------|------|------------------|
| CVE-2026-89425 | **HIGH**（DoS） | jackson-core：无效 token 路径缺 `maxErrorTokenLength` 限制，StringBuilder 无界增长 | **相关**：服务端反序列化客户端请求体，恶意 JSON 可触发内存耗尽 |
| CVE-2026-89407 | **HIGH**（ReDoS） | jackson-core：`NumberInput.PATTERN_FLOAT` 二次回溯 | **相关**：请求体中畸形浮点数字面量 |
| CVE-2026-68494 | **HIGH**（DoS） | jackson-core：异步解析器数字长度限制可被分块累积绕过（GHSA-72hv 不完全修复） | **相关**：同上请求体路径 |
| CVE-2026-91777 | **HIGH**（DoS） | jackson-databind：前向引用二次完成复杂度 | **相关**：请求体 JSON 结构 |
| CVE-2026-91776 | MODERATE（DoS） | 保留每个未知原始类型 ID | 弱相关（需配合多态特性） |
| CVE-2026-59888 | MODERATE | `@JsonIgnore` 可被 PropertyNamingStrategy 绕过 | 不相关：未使用 |
| CVE-2026-59889 | MODERATE | `@JsonView` 对 `@JsonUnwrapped` 容器失效 | 不相关：未使用 |
| CVE-2026-54515 | MODERATE | 大小写敏感绕过 per-property `@JsonIgnoreProperties` | 不相关：未使用 |
| CVE-2026-83557 | MODERATE | `DefaultBaseTypeLimitingValidator` 不安全基类型清单不全（`Comparable` 缺失） | 不相关：未启用多态校验器 |
| CVE-2026-54514 | MODERATE（SSRF） | `InetSocketAddress` 反序列化触发即时 DNS 解析 | 不相关：DTO 无该类型字段 |
| CVE-2026-77310 | MODERATE（SSRF） | CVE-2026-54514 不完全修复（`InetAddress`） | 不相关：同上 |
| CVE-2026-54512 | **HIGH**（RCE 面） | PolymorphicTypeValidator 泛型参数绕过→任意类实例化 | **不可利用**：代码未启用多态类型处理（无 `enableDefaultTyping`/`@JsonTypeInfo`，`ObjectMapper` 为默认构造 + JavaTimeModule） |
| CVE-2026-54513 | **HIGH**（RCE 面） | `BasicPolymorphicTypeValidator` 数组子类型白名单绕过 | **不可利用**：同上 |
| CVE-2026-19032 | MODERATE | Path 反序列化缺 scheme 白名单（FileSystemProvider 解析） | 不相关：无反序列化 Path 字段 |
| CVE-2026-18401 | MODERATE（DoS） | 异步解析器数字长度约束绕过 | **相关**：请求体路径 |
| CVE-2026-68497 | **HIGH**（DoS） | `Duration`/`XMLGregorianCalendar` 无界数字解析 | 弱相关：DTO 无该类型 |

**结论**：4 条 HIGH DoS 类通告落在「服务端解析不可信 JSON」的真实攻击面上（未认证可达，与 `/draws`、`/materials` 请求体相关），必须升级；RCE 面两条因未启用多态特性而不可利用（属纵深防御失效而非现实风险，仍以升级一并关闭）。

## 3. 处置与复扫结果

- **升级**：`server/pom.xml` `jackson.version` 2.20.0 → **2.23.0**（覆盖全部 16 条通告的修复版本：2.x 线 2.21.7/2.22.3 均已满足，2.23.0 为当前 2.x 最新发行版；三项 jackson 构件 databind/core/annotations 及 jsr310 同步）
- **兼容性验证**：`verify-muse.ps1` 全绿（java-tests 59/0/0、rust-tests 7/0、desktop-check/build、java-package 五步 exit 0）；证据 `artifacts/jackson-upgrade-verify.log`
- **复扫**：`python artifacts/dependency-scan.py` → **163 包（30 Maven + 133 crates.io）0 漏洞**

## 4. 已知限制

- OSV 覆盖以公开披露为准，无法替代商业 SCA 的深度；但对主流生态（Maven/crates.io）与 GitHub Advisory 聚合后覆盖面充分。
- 快照式扫描：新通告随时可能出现，依赖变更或发布前应重跑 `artifacts/dependency-scan.py`。
- 本扫描只覆盖**直接+传递依赖清单**，不含运行时镜像层（Docker 基础镜像自身 CVE 不在范围；发布容器化时需另行处理）。
- NVD 直连不可达时可能遗漏仅有 NVD 收录而 OSV 未收录的极少数旧通告——本轮 OSV 与 GHSA 数据一致，无迹象表明存在此类缺口。

## 5. 复现方式

```bash
# 1. 刷新依赖树（版本变更后）
cd server && mvn -B -q dependency:tree -DoutputType=text -DoutputFile=../artifacts/java-dependency-tree.txt
cargo tree --manifest-path crates/muse-core/Cargo.toml --prefix none | sort -u > artifacts/rust-dep-tree.txt
cargo tree --manifest-path apps/desktop/Cargo.toml --prefix none | sort -u >> artifacts/rust-dep-tree.txt
# 2. 扫描（需 api.osv.dev 可达）
cd artifacts && python dependency-scan.py   # 输出 dependency-scan-results.json；exit 0 = 清零
```