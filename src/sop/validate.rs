//! SOP 校验 —— 纯函数，不碰磁盘、不碰 DB。
//!
//! 铁律：**一次报完所有错误**，不是遇到第一个就 return。
//! 所以所有检查都往 `Vec<String>` 里 ty。

use super::spec::{SopSpec, StepNode};
use std::collections::{HashMap, HashSet};
use uuid::Uuid;

/// 已知的节点类型。与 `models::flow::StepType` 保持一致。
const KNOWN_TYPES: [&str; 6] = [
    "user_talk",
    "send_command",
    "switch_mode",
    "scene",
    "prune",
    "tool_call",
];

/// 校验一份 spec。`dir_name` 是它所在的目录名，用来比对 `name`。
///
/// 返回全部错误；空 vec = 通过。
pub fn validate(spec: &SopSpec, dir_name: &str) -> Vec<String> {
    let mut errs = Vec::new();

    check_header(spec, dir_name, &mut errs);
    check_entry(spec, &mut errs);
    check_meta_tools(spec, &mut errs);

    let by_id = check_nodes(spec, &mut errs);
    check_edges(spec, &by_id, &mut errs);
    check_modes(spec, &mut errs);
    check_cycle(spec, &by_id, &mut errs);

    errs
}

// ── 元工具开关 ──

/// `enable_invoke` / `enable_request` 依赖 `meta_tools`。
///
/// 没有 `tool.list` / `tool.detail` 时，模型既不知道有哪些工具、也不知道
/// 参数怎么写，单独的 `tool.invoke` 等于空转；`tool.request` 同理 ——
/// 它得先看见清单才知道该申请哪个。这种情况属于配置错误，直接拦下，
/// 而不是下发一个用不了的工具让模型瞎试。
fn check_meta_tools(spec: &SopSpec, errs: &mut Vec<String>) {
    if spec.enable_invoke && !spec.meta_tools {
        errs.push("enable_invoke: true 需要同时开启 meta_tools".to_string());
    }
    if spec.enable_request && !spec.meta_tools {
        errs.push("enable_request: true 需要同时开启 meta_tools".to_string());
    }
}

// ── 头部与提示词 ──

fn check_header(spec: &SopSpec, dir_name: &str, errs: &mut Vec<String>) {
    if spec.api_version != 1 {
        errs.push(format!(
            "不支持的 apiVersion: {}（只认 1）",
            spec.api_version
        ));
    }
    if spec.name != dir_name {
        errs.push(format!(
            "目录名与 name 不符: 目录 `{dir_name}`，name `{}`",
            spec.name
        ));
    }
    if spec.prompt.layout.trim().is_empty() {
        errs.push("prompt.layout 为空".to_string());
    }
    // 写了个空串的 default_model 等于没写，但会让人以为配上了。
    if let Some(m) = &spec.default_model {
        if m.trim().is_empty() {
            errs.push("default_model 是空字符串（要嘛删掉这个字段，要嘛写个模型 id）".to_string());
        }
    }
}

// ── 起点 ──

fn check_entry(spec: &SopSpec, errs: &mut Vec<String>) {
    if spec.nodes.is_empty() {
        errs.push("nodes 为空".to_string());
        return;
    }
    if !spec.nodes.iter().any(|n| n.id == spec.entry) {
        errs.push(format!("entry 指向不存在的节点: {}", spec.entry));
    }
}

// ── 节点本身 ──

/// 检查每个节点，同时建出 `id → 节点` 的索引给后面用。
/// 重复 id 只报一次错，索引里保留第一个。
fn check_nodes<'a>(spec: &'a SopSpec, errs: &mut Vec<String>) -> HashMap<Uuid, &'a StepNode> {
    let mut by_id: HashMap<Uuid, &StepNode> = HashMap::new();
    let mut seen: HashSet<Uuid> = HashSet::new();

    for node in &spec.nodes {
        if !seen.insert(node.id) {
            errs.push(format!("重复的节点 id: {}", node.id));
            continue;
        }
        by_id.insert(node.id, node);

        if !KNOWN_TYPES.contains(&node.r#type.as_str()) {
            errs.push(format!(
                "节点 {} 的类型未知: `{}`（只认 {}）",
                node.id,
                node.r#type,
                KNOWN_TYPES.join(" / ")
            ));
            continue;
        }

        // `switch_mode` 必须真指向一个模式。
        //
        // 运行期 `SwitchModeExecutor` 缺 `mode_id` 就直接报错、整条流程停下 ——
        // 与其跑到那一步才发现，不如在文件层面拦住。
        if node.r#type == "switch_mode" {
            match node_mode_id(node) {
                None => errs.push(format!(
                    "switch_mode 节点 {} 缺 mode_id（要切到哪个模式）",
                    node.id
                )),
                // 存在性由 `check_edges` 统一查（两种 key 写法都认）
                Some(_) => {}
            }
        }

        // `send_command` 必须真有一条指令。
        if node.r#type == "send_command" {
            let content = node
                .config
                .get("content")
                .and_then(|v| v.as_str())
                .unwrap_or("");
            if content.trim().is_empty() {
                errs.push(format!("send_command 节点 {} 缺 content", node.id));
            }

            // `max_loops`：写了就必须是正整数。写 0 在运行期等于「不限制」，
            // 但读起来像「跑 0 轮」，是个静默踩坑点，这里拦住。
            if let Some(v) = node.config.get("max_loops") {
                match v.as_u64() {
                    Some(0) | None => errs.push(format!(
                        "send_command 节点 {} 的 max_loops 必须是正整数（不限制就删掉这个字段）",
                        node.id
                    )),
                    _ => {}
                }
            }

            // `keep_turn` 只接受布尔值。
            if let Some(v) = node.config.get("keep_turn") {
                if !v.is_boolean() {
                    errs.push(format!(
                        "send_command 节点 {} 的 keep_turn 必须是 true / false",
                        node.id
                    ));
                }
            }

            // `attach_input` 只接受布尔值。
            //
            // 运行期读的是 `as_bool().unwrap_or(false)`，写 `"yes"` 会**静默**
            // 当成没开 —— 用户以为配上了，实际根本不问他要输入，而且运行期
            // 一点迹象都没有，只能靠这里拦。
            match node.config.get("attach_input") {
                None => {}
                Some(v) if !v.is_boolean() => errs.push(format!(
                    "send_command 节点 {} 的 attach_input 必须是 true / false",
                    node.id
                )),
                Some(_) => {}
            }

            // `input_hint` 必须是字符串；写了空串等于没写（前端会退回默认文案），
            // 但写的人多半是想让用户看见这句提示，空串说明填错了，拦下来更好。
            if let Some(v) = node.config.get("input_hint") {
                match v.as_str() {
                    None => errs.push(format!(
                        "send_command 节点 {} 的 input_hint 必须是字符串",
                        node.id
                    )),
                    Some(s) if s.trim().is_empty() => errs.push(format!(
                        "send_command 节点 {} 的 input_hint 是空串（不想要提示就删掉这个字段）",
                        node.id
                    )),
                    Some(_) => {}
                }
            }
        }

        // tool_call 必须真指向一个工具，参数必须是对象。
        if node.r#type == "tool_call" {
            check_tool_call(node, errs);
        }
    }

    by_id
}

/// `tool_call` 节点的配置检查。
///
/// **不在这里查工具是否已注册**：SOP 是磁盘上的文件，可以离线编辑，而工具集合是
/// 运行期才完整的（`fs.*` / `web.*` 由 host 客户端连上才出现）。加载期就拦「工具没
/// 注册过」会让一份完全正确的 SOP 在客户端没上线时被判定为坏文件。工具名查存在性
/// 走 API 侧（`check_tool`），加载期只管形状。
fn check_tool_call(node: &StepNode, errs: &mut Vec<String>) {
    let tool = node
        .config
        .get("tool")
        .and_then(|v| v.as_str())
        .unwrap_or("");
    if tool.trim().is_empty() {
        errs.push(format!(
            "tool_call 节点 {} 缺 tool（要调哪个工具，写内部名，如 fs.read_file）",
            node.id
        ));
    } else if !tool.trim().contains('.') {
        errs.push(format!(
            "tool_call 节点 {} 的工具名不合法: `{tool}`（内部名用点分隔，如 fs.read_file）",
            node.id
        ));
    }

    match node.config.get("params") {
        None | Some(serde_json::Value::Null) => {} // 没参数 = 空对象，合法
        Some(serde_json::Value::Object(_)) => {}
        Some(_) => errs.push(format!(
            "tool_call 节点 {} 的 params 必须是对象（如 {{ path: a.txt }}）",
            node.id
        )),
    }
}

// ── 连线与模式引用 ──
fn check_edges(spec: &SopSpec, by_id: &HashMap<Uuid, &StepNode>, errs: &mut Vec<String>) {
    for node in &spec.nodes {
        for target in &node.next {
            if !by_id.contains_key(target) {
                errs.push(format!("节点 {} 的连线指向不存在的节点: {target}", node.id));
            }
        }

        // 节点若声明了 mode，必须在本 SOP 的 modes 里定义过。
        if let Some(mode_id) = node_mode_id(node) {
            if !spec.modes.contains_key(&mode_id) {
                errs.push(format!("节点 {} 引用了未定义的模式: {}", node.id, mode_id));
            }
        }
    }
}

/// 从节点 config 里取 mode id。
///
/// 故意同时认 `mode` 和 `mode_id` 两个 key：前者是方案文档里的写法，
/// 后者是现有 `SwitchModeExecutor` 真实读取的字段（`executor.rs` 读 `mode_id`）。
/// 两种都认，避免文件写一种、代码读另一种造成“看上去没配”。
pub fn node_mode_id(node: &StepNode) -> Option<Uuid> {
    let raw = node
        .config
        .get("mode_id")
        .or_else(|| node.config.get("mode"))?;
    raw.as_str().and_then(|s| Uuid::parse_str(s).ok())
}

fn check_modes(spec: &SopSpec, errs: &mut Vec<String>) {
    for (id, mode) in &spec.modes {
        if mode.name.trim().is_empty() {
            errs.push(format!("模式 {id} 缺 name"));
        }

        // 模式里挂的策略名必须在顶层 `policies` 库里定义过。
        //
        // 这一条是**静默失效的主要来源**：`modes.*.policies` 写的是策略的
        // key，写成 `PolicyDef.name`（中文显示名）时，加载期放行、运行期
        // `spec.policies.get(name)` 拿到 None 后被 `continue` 跳过 —— 表现
        // 就是「策略明明配了，却不生效」，而且没有任何报错。所以在加载期拦住。
        for (tool, names) in &mode.policies {
            for name in names {
                match spec.policies.get(name) {
                    None => errs.push(format!(
                        "模式「{}」({id}) 给工具 {tool} 引用了未定义的策略: `{name}`\
（`modes.*.policies` 要写 `policies` 下的 key，不是它的 name 显示名）",
                        mode.name
                    )),
                    Some(def) => {
                        // 策略声明归属的工具，和挂载它的工具对不上 → 它永远命中不了
                        // （裁决按 `policy.tool == 当前工具` 匹配）。
                        if !def.tool.is_empty() && def.tool != *tool {
                            errs.push(format!(
                                "模式「{}」({id}) 把策略 `{name}` 挂在工具 {tool} 下，但该策略声明归属 {} —— 它永远不会被命中",
                                mode.name, def.tool,
                            ));
                        }
                    }
                }
            }
        }
    }

    // 策略自身的字段检查（与模式是否引用无关）。
    check_policies(spec, errs);

    // 默认模式若声明了，必须真在 modes 里。
    if let Some(dm) = spec.default_mode {
        if !spec.modes.contains_key(&dm) {
            errs.push(format!("default_mode 指向未定义的模式: {dm}"));
        }
    }
}

/// 检查顶层 `policies` 库里每一条定义的自身合法性。
fn check_policies(spec: &SopSpec, errs: &mut Vec<String>) {
    const KINDS: [&str; 3] = ["blacklist", "whitelist", "danger"];

    for (key, def) in &spec.policies {
        if !KINDS.contains(&def.kind.as_str()) {
            errs.push(format!(
                "策略 `{key}` 的 kind 未知: `{}`（只认 {}）",
                def.kind,
                KINDS.join(" / ")
            ));
        }
        // 裁决按「策略自身的 tool 匹配当前工具」，tool 空则永远命中不了。
        if def.tool.trim().is_empty() {
            errs.push(format!("策略 `{key}` 缺 tool（归属哪个工具）"));
        }
        if def.script.trim().is_empty() {
            errs.push(format!("策略 `{key}` 的 script 为空"));
        }
        // 期望值合法性：写错了会让测试永远失败，早点指出来。
        for (i, c) in def.cases.iter().enumerate() {
            let ok = match def.kind.as_str() {
                "danger" => matches!(c.expect.as_str(), "safe" | "risky"),
                _ => matches!(c.expect.as_str(), "pass" | "ask" | "deny"),
            };
            if !ok {
                errs.push(format!(
                    "策略 `{key}` 第 {} 条用例的 expect 非法: `{}`（kind={} 只认 {}）",
                    i + 1,
                    c.expect,
                    def.kind,
                    if def.kind == "danger" {
                        "safe / risky"
                    } else {
                        "pass / ask / deny"
                    }
                ));
            }
        }
    }
}

// ── 无环 ──

/// 深搜找环。`user_talk` 节点是天然的出口（它停住等用户），
/// 所以从它出发的环不算致命 —— 与 `drive()` 的行为一致。
fn check_cycle(spec: &SopSpec, by_id: &HashMap<Uuid, &StepNode>, errs: &mut Vec<String>) {
    #[derive(Clone, Copy, PartialEq)]
    enum Mark {
        White,
        Gray,
        Black,
    }

    let mut marks: HashMap<Uuid, Mark> = spec.nodes.iter().map(|n| (n.id, Mark::White)).collect();

    // 递归改迭代太缛，这里节点数很小（几十个），递归深度安全。
    fn dfs(
        id: Uuid,
        by_id: &HashMap<Uuid, &StepNode>,
        marks: &mut HashMap<Uuid, Mark>,
        path: &mut Vec<Uuid>,
    ) -> Option<Vec<Uuid>> {
        marks.insert(id, Mark::Gray);
        path.push(id);

        let Some(node) = by_id.get(&id) else {
            path.pop();
            marks.insert(id, Mark::Black);
            return None;
        };

        // `user_talk` 是安全停点：流程到这里就停住等用户，不会自动继续，
        // 所以它的下游不算「自动可达到」，不参与找环。
        if node.r#type == "user_talk" {
            path.pop();
            marks.insert(id, Mark::Black);
            return None;
        }

        for t in &node.next {
            let t = *t;
            match marks.get(&t).copied().unwrap_or(Mark::Black) {
                Mark::Gray => {
                    // 找到环：从 path 里 to 第一次出现的位置切到末尾。
                    let start = path.iter().position(|x| *x == t).unwrap_or(0);
                    let mut cycle = path[start..].to_vec();
                    cycle.push(t);
                    return Some(cycle);
                }
                Mark::White => {
                    if let Some(cycle) = dfs(t, by_id, marks, path) {
                        return Some(cycle);
                    }
                }
                Mark::Black => {}
            }
        }

        path.pop();
        marks.insert(id, Mark::Black);
        None
    }

    // 从每个没访问过的节点出发搜。`user_talk` 的下游在 dfs 里已被剪掉，
    // 所以这里不用再过滤起点。
    let starts: Vec<Uuid> = spec.nodes.iter().map(|n| n.id).collect();

    for start in starts {
        if marks.get(&start).copied() != Some(Mark::White) {
            continue;
        }
        let mut path = Vec::new();
        if let Some(cycle) = dfs(start, by_id, &mut marks, &mut path) {
            let shown: Vec<String> = cycle.iter().map(|u| short(u)).collect();
            errs.push(format!("节点存在环: {}", shown.join(" → ")));
            // 一个环足够了，别把一个环报成十条。
            break;
        }
    }
}

/// 节点 id 只显示前 8 位，报错才看得下去。
fn short(id: &Uuid) -> String {
    id.to_string().chars().take(8).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sop::spec::{ModeDef, PolicyCase, PolicyDef, PromptSpec};

    fn node(id: Uuid, ty: &str) -> StepNode {
        StepNode {
            id,
            r#type: ty.to_string(),
            title: String::new(),
            config: serde_json::json!({}),
            next: Vec::new(),
            position: None,
        }
    }

    fn base_spec(nodes: Vec<StepNode>, entry: Uuid) -> SopSpec {
        SopSpec {
            api_version: 1,
            name: "demo".to_string(),
            title: None,
            description: None,
            version: None,
            prompt: PromptSpec {
                layout: "你是助手".to_string(),
            },
            tools: Default::default(),
            modes: Default::default(),
            policies: Default::default(),
            default_mode: None,
            default_model: None,
            meta_tools: false,
            enable_invoke: false,
            enable_request: false,
            scripts: Default::default(),
            entry,
            nodes,
        }
    }

    const A: Uuid = Uuid::from_u128(1);
    const B: Uuid = Uuid::from_u128(2);

    // 测什么：一条最简单的流程——两个「等用户说话」节点前后相连。
    // 期望：能正常加载，一条错都不报。
    #[test]
    fn ok_when_simple_flow() {
        let mut a = node(A, "user_talk");
        a.next = vec![B];
        let b = node(B, "user_talk");
        let spec = base_spec(vec![a, b], A);
        assert_eq!(validate(&spec, "demo"), Vec::<String>::new());
    }

    // 测什么：文件里同时存在好几处毛病——目录名对不上、一个节点都没有。
    // 期望：一次把两条错都报出来，而不是报完第一条就停。
    #[test]
    fn reports_all_errors_at_once() {
        let spec = base_spec(vec![], Uuid::from_u128(9));
        let errs = validate(&spec, "wrong-dir");
        // 目录名不符 + prompt 空不了但 nodes 空 + entry 不存在，至少三条。
        assert!(errs.len() >= 2, "应当一次报出多条，实际: {errs:?}");
        assert!(errs.iter().any(|e| e.contains("目录名与 name 不符")));
        assert!(errs.iter().any(|e| e.contains("nodes 为空")));
    }

    // 测什么：两个节点用了同一个 id（id 本该唯一）。
    // 期望：报「重复的节点 id」。
    #[test]
    fn detects_duplicate_id() {
        let spec = base_spec(vec![node(A, "user_talk"), node(A, "user_talk")], A);
        let errs = validate(&spec, "demo");
        assert!(errs.iter().any(|e| e.contains("重复的节点 id")));
    }

    // 测什么：某个节点的下一步指向一个根本不存在的节点（悬空连线）。
    // 期望：报「指向不存在的节点」。
    #[test]
    fn detects_dangling_edge() {
        let mut a = node(A, "user_talk");
        a.next = vec![Uuid::from_u128(99)];
        let spec = base_spec(vec![a], A);
        let errs = validate(&spec, "demo");
        assert!(
            errs.iter().any(|e| e.contains("指向不存在的节点")),
            "实际: {errs:?}"
        );
    }

    // 测什么：两个「自动发指令」节点互相指来指去，A→B→A 死循环。
    // 期望：报「存在环」。因为这种节点会自动一路跑下去，不会停下来，真跑就是死循环。
    #[test]
    fn detects_cycle_among_non_user_talk() {
        let mut a = node(A, "send_command");
        a.config = serde_json::json!({ "content": "hi" });
        a.next = vec![B];
        let mut b = node(B, "send_command");
        b.config = serde_json::json!({ "content": "yo" });
        b.next = vec![A];
        let spec = base_spec(vec![a, b], A);
        let errs = validate(&spec, "demo");
        assert!(errs.iter().any(|e| e.contains("存在环")), "实际: {errs:?}");
    }

    // 测什么：转圈了，但中间隔着一个「等用户说话」的节点：A(等用户) → B(自动) → A(等用户)。
    // 期望：不报错。因为跑到 A 就停住等用户了，不会自动绕圈子。这是正常的「问一句、答一句」流程。
    #[test]
    fn cycle_through_user_talk_is_allowed() {
        let mut a = node(A, "user_talk");
        a.next = vec![B];
        let mut b = node(B, "send_command");
        b.config = serde_json::json!({ "content": "hi" });
        b.next = vec![A];
        let spec = base_spec(vec![a, b], A);
        assert_eq!(validate(&spec, "demo"), Vec::<String>::new());
    }

    // 测什么：「自动发指令」的节点，内容是几个空格，等于什么都没写。
    // 期望：报「缺 content」。验证我们查的是「去掉空白后是否为空」，而不是「字段存不存在」。
    #[test]
    fn send_command_requires_content() {
        let spec = base_spec(
            vec![{
                let mut n = node(A, "send_command");
                n.config = serde_json::json!({ "content": "  " });
                n
            }],
            A,
        );
        let errs = validate(&spec, "demo");
        assert!(errs.iter().any(|e| e.contains("缺 content")));
    }

    // 测什么：节点声明要用某个「模式」（放行策略），但文件的 modes 里根本没定义这个 id。
    // 期望：报「未定义的模式」。
    #[test]
    fn unknown_mode_reference() {
        let mut a = node(A, "switch_mode");
        a.config = serde_json::json!({ "mode_id": Uuid::from_u128(7).to_string() });
        let spec = base_spec(vec![a], A);
        let errs = validate(&spec, "demo");
        assert!(
            errs.iter().any(|e| e.contains("未定义的模式")),
            "实际: {errs:?}"
        );
    }

    // 测什么：switch_mode 节点压根没写 mode_id。
    // 期望：加载期就报错。运行期它会直接让整条流程停下，早点说出来。
    #[test]
    fn switch_mode_without_mode_id_is_rejected() {
        let spec = base_spec(vec![node(A, "switch_mode")], A);
        let errs = validate(&spec, "demo");
        assert!(
            errs.iter()
                .any(|e| e.contains("switch_mode") && e.contains("缺 mode_id")),
            "实际: {errs:?}"
        );
    }

    // 测什么：`default_mode` 写了一个 modes 里没有的 id。
    // 期望：报错。默认模式指错地方，会话开局就会拿到一个不存在的策略。
    #[test]
    fn unknown_default_mode_is_rejected() {
        let spec = base_spec(vec![node(A, "user_talk")], A);
        let mut spec = spec;
        spec.default_mode = Some(Uuid::from_u128(99));
        let errs = validate(&spec, "demo");
        assert!(
            errs.iter().any(|e| e.contains("default_mode")),
            "实际: {errs:?}"
        );
    }

    // 测什么：`default_mode` 指向 modes 里真实存在的那个。
    // 期望：不报错。
    #[test]
    fn declared_default_mode_is_accepted() {
        let mode_id = Uuid::from_u128(7);
        let mut spec = base_spec(vec![node(A, "user_talk")], A);
        spec.modes.insert(
            mode_id,
            ModeDef {
                name: "只读".to_string(),
                auto_run: Default::default(),
                policies: Default::default(),
            },
        );
        spec.default_mode = Some(mode_id);
        let errs = validate(&spec, "demo");
        assert!(errs.is_empty(), "实际: {errs:?}");
    }

    // 测什么：节点写的 key 是 `mode`（不是 `mode_id`），且该模式确实在 modes 里定义过。
    // 期望：不报错。验证两种 key 写法都认，避免文件写一种、代码读另一种。
    #[test]
    fn mode_declared_is_accepted() {
        let mode_id = Uuid::from_u128(7);
        let mut a = node(A, "send_command");
        a.config = serde_json::json!({ "content": "hi", "mode": mode_id.to_string() });
        let mut spec = base_spec(vec![a], A);
        spec.modes.insert(
            mode_id,
            ModeDef {
                name: "strict".to_string(),
                auto_run: Default::default(),
                policies: Default::default(),
            },
        );
        assert_eq!(validate(&spec, "demo"), Vec::<String>::new());
    }

    // 测什么：`tool_call` 节点写了工具名，但参数写成了数组（不是对象）。
    // 期望：报 params 必须是对象。工具入参一律按对象处理，写数组是典型的「以为能通」。
    #[test]
    fn tool_call_requires_object_params() {
        let mut n = node(A, "tool_call");
        n.config = serde_json::json!({ "tool": "fs.read_file", "params": [1, 2] });
        let spec = base_spec(vec![n], A);
        let errs = validate(&spec, "demo");
        assert!(
            errs.iter().any(|e| e.contains("params 必须是对象")),
            "实际: {errs:?}"
        );
    }

    // 测什么：`tool_call` 节点没写 tool；另一个写了不带点的名字。
    // 期望：两条错都报出来，且都点名是 tool_call 的问题。
    #[test]
    fn tool_call_requires_dotted_tool_name() {
        let bare = node(A, "tool_call");
        let mut nodot = node(B, "tool_call");
        nodot.config = serde_json::json!({ "tool": "read_file" });
        let spec = base_spec(vec![bare, nodot], A);
        let errs = validate(&spec, "demo");
        assert!(errs.iter().any(|e| e.contains("缺 tool")), "实际: {errs:?}");
        assert!(
            errs.iter().any(|e| e.contains("工具名不合法")),
            "实际: {errs:?}"
        );
    }

    // 测什么：一份正常的 tool_call 节点（工具名带点、params 是对象）。
    // 期望：不报错。同时验证「工具有没有真注册」**不在加载期**查 ——
    // 离线编辑 SOP 时工具集合还不完整，加载期拦会让好文件被判坏。
    #[test]
    fn tool_call_ok_with_valid_shape() {
        let mut n = node(A, "tool_call");
        n.config = serde_json::json!({ "tool": "fs.read_file", "params": { "path": "a.txt" } });
        let spec = base_spec(vec![n], A);
        assert_eq!(validate(&spec, "demo"), Vec::<String>::new());
    }

    fn pol(kind: &str, tool: &str, cases: Vec<(&str, &str)>) -> PolicyDef {
        PolicyDef {
            kind: kind.to_string(),
            tool: tool.to_string(),
            name: String::new(),
            script: "function check(params) return 'pass' end".to_string(),
            cases: cases
                .into_iter()
                .map(|(p, e)| PolicyCase {
                    params: serde_json::json!({ "command": p }),
                    expect: e.to_string(),
                })
                .collect(),
        }
    }

    // 测什么：模式给某工具挂了一条策略，但顶层 `policies` 里没定义这个名字。
    // 期望：加载期就报错。这是「策略配了却不生效」最常见的来源 ——
    // 运行期只是被 continue 跳过，不报错，所以必须在加载期拦住。
    #[test]
    fn unknown_policy_reference_is_rejected() {
        let mode_id = Uuid::from_u128(7);
        let mut spec = base_spec(vec![node(A, "user_talk")], A);
        let mut mode = ModeDef {
            name: "m".to_string(),
            auto_run: Default::default(),
            policies: Default::default(),
        };
        mode.policies.insert(
            "fs.run_command".to_string(),
            vec!["不存在的策略".to_string()],
        );
        spec.modes.insert(mode_id, mode);
        let errs = validate(&spec, "demo");
        assert!(
            errs.iter().any(|e| e.contains("引用了未定义的策略")),
            "实际: {errs:?}"
        );
    }

    // 测什么：策略定义声明归属 fs.run_command，却被挂到 fs.edit_file 下。
    // 期望：报错。裁决按「策略自身 tool == 当前工具」匹配，挂错了永远不会命中。
    #[test]
    fn policy_tool_mismatch_is_rejected() {
        let mode_id = Uuid::from_u128(7);
        let mut spec = base_spec(vec![node(A, "user_talk")], A);
        spec.policies
            .insert("p1".to_string(), pol("whitelist", "fs.run_command", vec![]));
        let mut mode = ModeDef {
            name: "m".to_string(),
            auto_run: Default::default(),
            policies: Default::default(),
        };
        mode.policies
            .insert("fs.edit_file".to_string(), vec!["p1".to_string()]);
        spec.modes.insert(mode_id, mode);
        let errs = validate(&spec, "demo");
        assert!(
            errs.iter().any(|e| e.contains("永远不会被命中")),
            "实际: {errs:?}"
        );
    }

    // 测什么：一条 danger 策略加两条用例，其中一条 expect 写错（danger 只认 safe/risky）。
    // 期望：只有写错的那条报错。同时验证 danger 不需要出现在任何 mode 里也不报错
    // —— 它是定义即生效，靠策略自身的 tool 匹配。
    #[test]
    fn danger_needs_no_binding_and_bad_expect_is_caught() {
        let mut spec = base_spec(vec![node(A, "user_talk")], A);
        spec.policies.insert(
            "danger1".to_string(),
            pol(
                "danger",
                "fs.run_command",
                vec![("rm -rf /", "risky"), ("ls", "pass")],
            ),
        );
        let errs = validate(&spec, "demo");
        assert_eq!(errs.len(), 1, "只该报 expect 非法: {errs:?}");
        assert!(errs[0].contains("expect 非法"), "实际: {errs:?}");

        // 把错的改对，应当一条错都没有 —— 且它没被任何 mode 引用。
        spec.policies.insert(
            "danger1".to_string(),
            pol(
                "danger",
                "fs.run_command",
                vec![("rm -rf /", "risky"), ("ls", "safe")],
            ),
        );
        assert_eq!(validate(&spec, "demo"), Vec::<String>::new());
    }
}
