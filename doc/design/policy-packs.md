# 策略包（Policy Packs）设计方案

> 状态：**草案 · 待项目有接受度后再实施**
> 关联：`doc/design/SOP.md`（SOP 纯文件化的前置设计）
> 目标读者：后续实施者、评审者

## 0. 一句话

策略从「焊死在 `sop.yaml` / DB 表里」解耦，变成**独立、可共享、可版本化、可组合的包**；SOP 只留「绑定」。共享走 GitHub（`repo@ref#path` 引用 + lock 锁定），复用走包依赖，覆盖走四层层叠。

---

## 1. 背景与问题

### 1.1 现状痛点

| 问题 | 表现 |
|---|---|
| 策略不可共享 | 策略只存在于 `sop.yaml` 内联或 DB `policies` 表，换一份 SOP 要重抄一遍脚本 |
| 复用无设计 | 没有「依赖另一个策略」的机制，只能复制粘贴 |
| 版本缺失 | 策略改了就改，无 tag、无锁定，今天能用明天可能炸 |
| SOP 千人千面难共享 | 整份 SOP 给所有人不合适（习惯不同），但「内容级」共享又无处安放 |

### 1.2 核心洞察

- **SOP = 流程**（节点/连线/提示词），单位是一个完整场景，天然一人一份。
- **策略 = 规则**（对工具调用的判断逻辑），天然可复用，与「在哪条流程里」无关。

两者是**正交的两种资产**，现在被错误地焊在一起。分野正确后，共享、版本、组合都各自清晰。

---

## 2. 三层资产结构

| 层 | 是什么 | 是否可共享/发版 | 类比 |
|---|---|---|---|
| **策略（Policy）** | 最小单元：`kind + tool + script + cases` | 否，太小 | 一个函数 |
| **策略包（Pack）** | 一组相关策略 + 版本 + 依赖 | **是**，共享/发布/引用单位 | npm 包 |
| **SOP 绑定（Binding）** | `mode.policies` 里写「工具 X 挂 包Y/策略Z」 | 否，SOP 私有 | import + 调用点 |

策略定义搬进**包**，SOP 只留**绑定**。`spec.policies` 内联保留，降级为最高优先级的**本地覆盖层**。

---

## 3. 引用文法

统一一条文法，SOP 和策略包共用：

```text
github:owner/repo@ref                  # 仓库根 = 整个包（单包仓库）
github:owner/repo@ref#path             # 只取仓库内 path 这个子目录为包
github:owner/repo@ref#packs/file-safety
```

- `@ref`：`@v1.2.0`（tag）、`@main`（分支）、`@<sha>`（commit）。
- `#path`：仓库内相对路径，`canonicalize` 后必须落在仓库目录内，禁止 `#../..`。
- 三元组 **`repo + ref + subdir`** 唯一定位一个可执行单元。

解析顺序：先解析 `@ref`（git fetch 对应 tag/branch/sha），再在 checkout 结果里按 `#path` 定位子目录。

---

## 4. 目录形态：一仓多包（monorepo）

```text
owner/lumina-policies/              # 一个仓库 = 一个「策略集合」
├── pack.yaml                       # 可选根包（整仓当默认包）
└── packs/
    ├── file-safety/
    │   ├── pack.yaml
    │   ├── policies/
    │   │   ├── deny-doc-demand.yaml
    │   │   └── deny-env-file.yaml
    │   └── cases/
    │       └── deny-doc-demand.cases.yaml
    └── command-safety/
        └── pack.yaml
```

**「包 = 叶子」原则**：一个目录最多等于一个包，包与包的逻辑关系**只**用 `depends` 声明，不靠目录嵌套解析（见 §7）。

### 4.1 pack.yaml

```yaml
apiVersion: 1
name: file-safety
version: 1.2.0
description: 保护 doc/demand、.env 等敏感文件不被编辑
depends:
  - github:owner/common-safety@v1.0.0
```

### 4.2 策略文件

```yaml
# policies/deny-doc-demand.yaml
kind: blacklist
tool: fs.edit_file
name: 禁止编辑 doc/demand 下的文档
script: |
  function check(params)
    -- ...
    return "pass"   -- 或 "deny:原因"（guard 只有这两个值）
  end
```

> guard 返回 `deny` **不是拒绝**，只是「不放行」—— 裁决层把它翻成「转人工询问」。
> 唯一的拒绝来源是 `danger` 的 `deny`。旧脚本返回的 `ask` 按非法值处理，同样归到
> `deny`（→ 询问），不会更宽松。

测试用例跟着策略走（同级 `cases/`），不再进 DB。

### 4.3 sop.yaml 里的绑定

```yaml
uses:
  policy_packs:
    - github:owner/lumina-policies@v1.2.0#packs/file-safety

modes:
  050af783-...:
    policies:
      fs.edit_file:
        - file-safety/deny-doc-demand     # 外部：包名/策略名
        - deny-binary                     # 裸名：L3 内联策略
```

---

## 5. 版本模型

**git 本身就是版本系统**，npm 的本质是 `tag + lock`：

| npm 概念 | 对应 |
|---|---|
| 包名 | `owner/repo` + `#path` |
| 版本号 | git tag（`v1.2.0`）/ 分支 / sha |
| `package-lock.json` | 本方案的 lock 文件 |
| `npm install` | 策略同步命令（解析 + 落 lock + 拉包） |

### 5.1 一仓多包的版本粒度

| 形态 | tag 写法 | 适用 |
|---|---|---|
| 仓库级 tag（默认） | `@v1.0.0#packs/file-safety` | 包一起发布 |
| 包名 tag | `@file-safety/v1.0.0#packs/file-safety` | 各包独立发版 |

默认仓库级，独立发版需求出现再上包名 tag。

### 5.2 lock 文件

```yaml
# lumina-policy.lock
resolved:
  - repo: github:owner/lumina-policies
    ref: v1.2.0
    subdir: packs/file-safety
    commit: 8f3a9c...
    files:
      pack.yaml: sha256:...
      policies/deny-doc-demand.yaml: sha256:...
    transitive:
      - github:owner/common-safety@v1.0.0   # 依赖闭包
```

- 启动按 lock 还原；无 lock 或失效才重新解析。
- 精确到**文件哈希**，仓库有无关 commit 不触发更新。

---

## 6. 查包与下载

### 6.1 查包（索引），按需演进

| 方案 | 成本 | 是否要服务 |
|---|---|---|
| A. 直接 URL 引用 | 零 | 否 |
| B. GitHub topic + Search API | 零 | GitHub 提供 |
| C. 索引仓库 `lumina/policy-packs` | 低（一个静态 `index.yaml` + 人工 PR 审核） | 否（静态文件） |
| D. 真 registry（npm 同款） | 高 | **是** |

**起步 B + C**：现在定 topic 约定（`lumina-policy-pack`），方案 B 立刻可用；同时建索引仓库走方案 C，前端「浏览包库」读它。

### 6.2 索引格式（按包记，不按仓库记）

```yaml
packs:
  - name: file-safety
    repo: github:owner/lumina-policies
    subdir: packs/file-safety      # 包在仓库里的位置
    latest: v1.2.0
    tags: [文件, 安全]
  - name: command-safety
    repo: github:owner/lumina-policies
    subdir: packs/command-safety
    latest: v1.2.0
```

同一仓库可贡献多个条目，各指向不同 `subdir`。**索引键 = `repo + subdir` 唯一**。

### 6.3 下载

只靠 git：`git clone --depth 1 --branch <ref> <repo>` 到本地缓存 `~/.lumina/cache/policies/<host>/<owner>/<repo>/<ref>/`。拉包走 git（无 rate limit），查包/列目录走 API/静态文件，两者分开，离线也能跑。

---

## 7. 嵌套与递归

| 问题 | 规则 |
|---|---|
| 目录嵌套（包里有包） | **禁止隐式嵌套**，子目录再放 pack.yaml 视为错误；复用靠 `depends`，覆盖靠层叠 |
| 依赖递归 | **允许** `depends` 链，DFS 闭包 |
| 循环依赖 | **拒绝**，加载报错 |
| 版本冲突 | **隔离**（Go MVS 思路），不扁平提升 |
| 最终产物 | 一张扁平决议表 + lock 文件，钉 sha 和文件哈希 |

要点：

- 文件系统嵌套解决「东西放哪」，包依赖解决「谁用谁」——**两者不混淆**。
- 策略是有安全后果的代码，**不许「版本提升」**导致某条判定逻辑被意外替换（隔离而非 npm 式 dedup）。
- 「包 = 叶子」：解析器只看 `depends` 字段，不去猜目录结构里的蕴含关系。

---

## 8. 四层层叠（CSS 式覆盖）

优先级从低到高（高覆盖低）：

```text
L0  全局基线      系统自带安全底线（builtin / 用户全局目录）
L1  用户策略包     ~/.lumina/policies/*        —— GitHub 拉来的标准包
L2  应用级策略包   <APP_ROOT>/.sops 同源       —— 项目私有习惯
L3  SOP 内联策略  sop.yaml 的 spec.policies    —— 这份 SOP 的个人差异
```

- **叠加**：不同名策略都生效。`danger` 多条取最严（`deny > risky > safe`）；
  黑名单全票 `pass` 才放行；白名单任一 `pass` 就放行。黑白名单只产出「放行 / 询问」，
  **不产生拒绝** —— 拒绝只来自 `danger` 的 `deny`。
- **覆盖**：`同 tool + 同策略名` 跨层出现 → 高优先级整条替换低优先级。
- **同层多包**：按声明顺序，后者覆盖前者（source order）。
- **组合**：策略链本身就是组合；包依赖（`depends`）是第二种组合。

这样「拿标准模板 + 保留个人习惯」成立：GitHub 拉一份标准文件安全包放 L1，个人 SOP 内联覆盖其中一条即可，不用 fork 整个包。

---

## 9. 运行时装配

`load_mode`（`src/agent/loop.rs`）的解析顺序改造为：

1. 把 L0–L2 按优先级合成一张「策略表」；
2. 用 L3（`spec.policies`）覆盖同名项；
3. 按 `mode.policies` 的绑定拼 chain（外部写 `包名/策略名`，内联写裸名）。

`modes.*.policies` 的引用值从「裸策略名」扩展为「`包/名` 或裸名」。

现有 `spec.policies`（L3 内联）保留，旧文件零迁移即可跑；DB `policies` 表退役，一次性导出为 builtin 基线包（`danger` 那批放 L0）。

---

## 10. 校验补充

`validate.rs` 新增检查，把现在的「静默跳过」变成「加载即报错」：

| 检查 | 失败提示 |
|---|---|
| `modes.*.policies` 引用的名字（含 `包/名`）真实存在 | 引用了不存在的策略: X |
| `PolicyDef.tool` 与挂载它的工具名一致 | 策略 X 的 tool 与挂载工具不匹配 |
| 包引用 `repo@ref#path` 可解析、ref 存在 | 包解析失败: X |
| 依赖闭包无环 | 包依赖存在环: A → B → A |

---

## 11. 与 SOP 共享的关系

节点共享（「获取一些节点」）是同构问题：把 SOP 子图做成**节点片段包**。策略包的整套机制（包/版本/lock/层叠）可原样复用，先不做，但命名和目录预留，不堵死。

---

## 12. 实施分期

| 期 | 范围 | 依赖 |
|---|---|---|
| P0 | 策略定义迁出 DB → builtin 基线包（L0） | 无 |
| P1 | 策略包解析 + `depends` + lock + 四层合成 | P0 |
| P2 | GitHub 引用 + 本地缓存 + 查包索引 | P1 |
| P3 | 节点片段包（复用同一套机制） | P1 |
| P4 | 真 registry（可选，规模瓶颈时） | P2 |

前两期不改变任何用户可见行为（只是把「焊死的策略」换成「等价的包」），是纯重构；P2 起才引入共享。

---

## 13. 开放决策点

1. 包的单位：目录=包（建议，可拆多文件、带 cases）还是单文件=包？
2. 版本模型：接受 git tag + lock，还是确实需要一个 registry？
3. 层叠层数：L0–L3 够不够，应用级 L2 是否这轮就上？
4. 覆盖粒度：按 `tool + 策略名` 精确覆盖（建议）还是按包覆盖？
5. 内联策略：保留 L3 内联，还是强制全走包、SOP 只许写引用？
6. DB `policies` 表：这轮退役，还是先留作全局基线、包机制跑稳再退？
7. 策略组合：包依赖这轮就设计，还是先只做「叠加 + 覆盖」？