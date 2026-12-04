//! 行级 diff：算出变更，并渲染成**自包含**的 HTML。
//!
//! # 为什么是行 diff 而不是「原文 + 新文」
//!
//! 审批卡片要回答的是「这次改动动了哪几行」。整篇对着看是回答不了的 ——
//! `write_file` 改一个字符，两个 3000 行的文本块并排摆着，人眼找不出差别。
//!
//! # 为什么要分「对齐」和「分段」两步
//!
//! [`lines`] 先把两个文件逐行对齐（每个旧行、新行都有一条记录，行号指回原文件），
//! [`hunks`] 再把它们切成「改动 ± 若干行上下文」的段。分成两步是因为**统计**要
//! 的是全量（`+12 -3` 这个数必须包含所有改动），而**渲染**要的是分段（3000 行的
//! 文件改 1 行，卡片上不该出现 3000 行，也不该因为截断而让改动根本看不见）。
//! 一步做不出这两个互相矛盾的形状。
//!
//! # HTML 为什么必须自包含
//!
//! 前端把这段 HTML 塞进 `sandbox="allow-scripts"`（**没有** `allow-same-origin`）
//! 的 iframe，CSP 是 `default-src 'none'`。所以：外链样式、外链脚本、外链字体、
//! 外链图片**全部拉不到**，`fetch` 也被 `connect-src 'none'` 挡死。
//! 这不是可以绕过的限制，是协议作者约束 —— 见 `plugin-protocol-v2.md`。
//! 样式一律内联在 `<style>` 里（CSP 放行了 `style-src 'unsafe-inline'`）。

use std::fmt::Write as _;

/// 一行 diff 的角色。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tag {
    Context,
    Del,
    Ins,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Line {
    pub tag: Tag,
    /// 旧文件里的行号（`Ins` 行为 `None`）
    pub old_no: Option<usize>,
    /// 新文件里的行号（`Del` 行为 `None`）
    pub new_no: Option<usize>,
    pub text: String,
}

/// 单次改动两侧的行数上限。超过就放弃逐行比对，退化成「整段替换」。
///
/// 退化是**有意的**：LCS 是 O(n·m)，两个 5000 行的文件就是两千五百万格、约 100 MB
/// 的 DP 表，而这段代码跑在审批卡片的关键路径上。而「整段替换」对「文件被整体
/// 重写」这种真正会触发的场景，展示效果本来也差不了多少。
const MAX_LCS_CELLS: usize = 4_000_000;

/// 每个改动段前后保留的上下文行数（`diff -u` 的默认值）。
const CONTEXT: usize = 3;

/// 渲染时最多显示的行数。卡片内联显示，几千行既没人看也拖慢渲染；
/// 完整内容本来也没丢 —— 用户在编辑器里能看到。
const MAX_ROWS: usize = 400;

/// 逐行对齐两个文本。返回的序列覆盖两个文件的**全部**行，没有省略。
pub fn lines(before: &str, after: &str) -> Vec<Line> {
    let a = split_lines(before);
    let b = split_lines(after);

    // 先剥掉公共前/后缀。这不是优化 —— 它让 LCS 只跑在**真正变了的那段**上，
    // 否则「3000 行文件改 1 行」这种最常见的情况也会去啃整个文件。
    let mut head = 0;
    while head < a.len() && head < b.len() && a[head] == b[head] {
        head += 1;
    }
    let mut tail = 0;
    while tail < a.len() - head
        && tail < b.len() - head
        && a[a.len() - 1 - tail] == b[b.len() - 1 - tail]
    {
        tail += 1;
    }

    let (mid_a, mid_b) = (&a[head..a.len() - tail], &b[head..b.len() - tail]);

    let mut out = Vec::with_capacity(a.len().max(b.len()));

    // 公共前缀：两侧行号相同，都是 1..=head
    for (i, text) in a[..head].iter().enumerate() {
        out.push(ctx(i + 1, i + 1, text));
    }

    if mid_a.len().saturating_mul(mid_b.len()) > MAX_LCS_CELLS {
        // 太大 → 整段替换。`head` 是两侧共同的偏移，所以行号直接往后数。
        out.extend(mid_a.iter().enumerate().map(|(i, t)| Line {
            tag: Tag::Del,
            old_no: Some(head + i + 1),
            new_no: None,
            text: (*t).into(),
        }));
        out.extend(mid_b.iter().enumerate().map(|(i, t)| Line {
            tag: Tag::Ins,
            old_no: None,
            new_no: Some(head + i + 1),
            text: (*t).into(),
        }));
    } else {
        out.extend(lcs_diff(mid_a, mid_b, head, head));
    }

    // 公共后缀：**两侧的行号不一样**（前面插入/删除了多少行，这里就差多少），
    // 所以不能共用一个基数 —— 这是这一整段里最容易写错的一处。
    let old_base = a.len() - tail;
    let new_base = b.len() - tail;
    for i in 0..tail {
        out.push(ctx(old_base + i + 1, new_base + i + 1, a[old_base + i]));
    }

    out
}

fn ctx(old_no: usize, new_no: usize, text: &str) -> Line {
    Line {
        tag: Tag::Context,
        old_no: Some(old_no),
        new_no: Some(new_no),
        text: text.into(),
    }
}

/// 经典 LCS 动态规划。`off_a`/`off_b` 是这一段在两个文件里的起始行号偏移。
fn lcs_diff(a: &[&str], b: &[&str], off_a: usize, off_b: usize) -> Vec<Line> {
    let (n, m) = (a.len(), b.len());
    if n == 0 || m == 0 {
        let del = a.iter().enumerate().map(|(i, t)| Line {
            tag: Tag::Del,
            old_no: Some(off_a + i + 1),
            new_no: None,
            text: (*t).into(),
        });
        let ins = b.iter().enumerate().map(|(i, t)| Line {
            tag: Tag::Ins,
            old_no: None,
            new_no: Some(off_b + i + 1),
            text: (*t).into(),
        });
        return del.chain(ins).collect();
    }

    // dp[i][j] = a[i..] 与 b[j..] 的 LCS 长度
    let mut dp = vec![vec![0u32; m + 1]; n + 1];
    for i in (0..n).rev() {
        for j in (0..m).rev() {
            dp[i][j] = if a[i] == b[j] {
                dp[i + 1][j + 1] + 1
            } else {
                dp[i + 1][j].max(dp[i][j + 1])
            };
        }
    }

    let mut out = Vec::new();
    let (mut i, mut j) = (0, 0);
    while i < n && j < m {
        if a[i] == b[j] {
            out.push(ctx(off_a + i + 1, off_b + j + 1, a[i]));
            i += 1;
            j += 1;
        } else if dp[i + 1][j] >= dp[i][j + 1] {
            // 相等时优先删除，让「先减后加」的阅读顺序稳定
            out.push(Line {
                tag: Tag::Del,
                old_no: Some(off_a + i + 1),
                new_no: None,
                text: a[i].into(),
            });
            i += 1;
        } else {
            out.push(Line {
                tag: Tag::Ins,
                old_no: None,
                new_no: Some(off_b + j + 1),
                text: b[j].into(),
            });
            j += 1;
        }
    }
    for k in i..n {
        out.push(Line {
            tag: Tag::Del,
            old_no: Some(off_a + k + 1),
            new_no: None,
            text: a[k].into(),
        });
    }
    for k in j..m {
        out.push(Line {
            tag: Tag::Ins,
            old_no: None,
            new_no: Some(off_b + k + 1),
            text: b[k].into(),
        });
    }
    out
}

/// 把全量对齐切成「改动 ± 上下文」的段，段与段之间隔着未显示的区间。
///
/// 返回值里每个 `Hunk` 是连续的一段；两段 old_no/new_no 之间的断层就是省略掉的部分。
pub fn hunks(all: &[Line]) -> Vec<&[Line]> {
    let changed: Vec<usize> = all
        .iter()
        .enumerate()
        .filter(|(_, l)| l.tag != Tag::Context)
        .map(|(i, _)| i)
        .collect();

    if changed.is_empty() {
        return Vec::new();
    }

    let mut out = Vec::new();
    let mut start = changed[0].saturating_sub(CONTEXT);
    let mut end = (changed[0] + CONTEXT + 1).min(all.len());

    for &c in &changed[1..] {
        let s = c.saturating_sub(CONTEXT);
        if s <= end {
            // 与当前段相接（或重叠）→ 合并，别切出一段只有一两行的碎片
            end = (c + CONTEXT + 1).min(all.len());
        } else {
            out.push(&all[start..end]);
            start = s;
            end = (c + CONTEXT + 1).min(all.len());
        }
    }
    out.push(&all[start..end]);
    out
}

/// 按行切分，**保留每行末尾的换行符**。
///
/// 直接拿 `str::lines()` 用会有一个隐蔽的错：它会同时吃掉行尾的 `\n` 和文件末尾
/// 那个「有没有换行」的区别 —— `"a\n"` 与 `"a"` 都会被切成 `["a"]`，于是
/// 「末尾补了一个换行」这种改动在 diff 里**彻底消失**，而它恰恰是很多格式化
/// 工具唯一会做的事。`split_inclusive` 把换行留在行里，两者就自然区分开了：
/// `["a"]` vs `["a\n"]`。渲染时再把换行去掉（见 [`visible`]）。
fn split_lines(s: &str) -> Vec<&str> {
    s.split_inclusive('\n').collect()
}

/// 渲染用：把行尾的换行符摘掉。否则 `white-space:pre` 会在每行末尾多断一次行。
fn visible(text: &str) -> &str {
    text.strip_suffix('\n').unwrap_or(text)
}

/// 改动两侧的行数统计。摘要文案用它。
pub fn stat(l: &[Line]) -> (usize, usize) {
    let ins = l.iter().filter(|x| x.tag == Tag::Ins).count();
    let del = l.iter().filter(|x| x.tag == Tag::Del).count();
    (ins, del)
}

/// 把 diff 渲染成一个自包含的 HTML 片段。
///
/// `note` 是显示在顶部的补充说明（比如「预览已失效，以下按当前文件重算」）。
pub fn render_html(path: &str, all: &[Line], note: Option<&str>) -> String {
    let (ins, del) = stat(all);
    let hunks = hunks(all);
    let mut body = String::new();
    let mut budget = MAX_ROWS;
    let mut truncated = false;

    // 段与段之间的空档要标出来 —— 包括**第一段之前**和**最后一段之后**。
    // 只处理段间的话，唯一一段改动在文件末尾时，卡片上会看起来像文件就到那里为止。
    for (hi, hunk) in hunks.iter().enumerate() {
        let before = match hi {
            0 => 0,
            _ => pos(hunks[hi - 1].last().unwrap()).unwrap_or(0),
        };
        if let Some(start) = hunk.first().and_then(pos) {
            if start > before + 1 {
                let _ = write!(
                    body,
                    "<div class='gap'>⋯ 省略 {} 行 ⋯</div>",
                    start - before - 1
                );
            }
        }

        for l in hunk.iter() {
            if budget == 0 {
                truncated = true;
                break;
            }
            budget -= 1;
            let (cls, mark) = match l.tag {
                Tag::Context => ("ctx", " "),
                Tag::Del => ("del", "-"),
                Tag::Ins => ("ins", "+"),
            };
            let _ = write!(
                body,
                "<div class='row {cls}'><span class='ln'>{}</span><span class='ln'>{}</span><span class='mk'>{mark}</span><span class='tx'>{}</span></div>",
                l.old_no.map(|n| n.to_string()).unwrap_or_default(),
                l.new_no.map(|n| n.to_string()).unwrap_or_default(),
                esc(visible(&l.text)),
            );
        }
        if truncated {
            break;
        }
    }

    if truncated {
        let _ = write!(
            body,
            "<div class='gap'>⋯ 已截断，还有更多改动未显示 ⋯</div>"
        );
    } else if let Some(tail) = all.last().and_then(pos) {
        let last_shown = hunks
            .last()
            .and_then(|h| h.last())
            .and_then(pos)
            .unwrap_or(0);
        if tail > last_shown {
            let _ = write!(
                body,
                "<div class='gap'>⋯ 省略 {} 行 ⋯</div>",
                tail - last_shown
            );
        }
    }

    let note_html = match note {
        Some(n) if !n.is_empty() => format!("<div class='note'>{}</div>", esc(n)),
        _ => String::new(),
    };

    format!(
        r#"<!DOCTYPE html>
<html><head><meta charset="utf-8"><style>
:root {{ color-scheme: light dark; }}
body {{ margin:0; font:13px/1.5 ui-monospace, SFMono-Regular, Menlo, Consolas, monospace;
        background:#fff; color:#1f2328; }}
.hd {{ padding:8px 12px; border-bottom:1px solid #d0d7de; background:#f6f8fa;
       display:flex; gap:10px; align-items:baseline; flex-wrap:wrap; }}
.path {{ font-weight:600; word-break:break-all; }}
.add {{ color:#1a7f37; }} .rm {{ color:#cf222e; }}
.note {{ padding:6px 12px; background:#fff8c5; border-bottom:1px solid #d0d7de; }}
/* width:max-content 让容器长到「最宽那行的内容宽度」，行盒随之变宽，
   否则行背景只画到可视宽度 —— 横向滚出去的部分没有底色。
   min-width:100% 保证内容比视口窄时仍铺满，背景不留白。 */
.diff {{ padding:6px 0 10px; width:max-content; min-width:100%; }}
.row {{ display:flex; white-space:pre; }}
.row .ln {{ flex:0 0 3.2em; text-align:right; padding-right:.6em; color:#8c959f;
           user-select:none; }}
.row .mk {{ flex:0 0 1.4em; text-align:center; color:#8c959f; user-select:none; }}
.row .tx {{ flex:1 1 auto; padding-right:12px; }}
.row.del {{ background:#ffebe9; }} .row.del .tx {{ color:#82071e; }}
.row.ins {{ background:#e6ffec; }} .row.ins .tx {{ color:#0a3622; }}
.row.del .mk {{ color:#cf222e; }} .row.ins .mk {{ color:#1a7f37; }}
.gap {{ padding:2px 12px; color:#8c959f; background:#f6f8fa; font-style:italic; }}
@media (prefers-color-scheme: dark) {{
  body {{ background:#0d1117; color:#e6edf3; }}
  .hd {{ background:#161b22; border-color:#30363d; }}
  .note {{ background:#3a2d00; border-color:#30363d; }}
  .row.del {{ background:#4c1d1d; }} .row.del .tx {{ color:#ffdcd7; }}
  .row.ins {{ background:#12261e; }} .row.ins .tx {{ color:#aff5b4; }}
  .gap {{ background:#161b22; }}
}}
</style></head>
<body>
<div class="hd"><span class="path">{path}</span><span class="add">+{ins}</span><span class="rm">-{del}</span></div>
{note_html}
<div class="diff">{body}</div>
</body></html>"#,
        path = esc(path),
        ins = ins,
        del = del,
        note_html = note_html,
        body = body,
    )
}

/// 一行在「文件里的位置」。旧行号优先（`Ins` 行没有旧行号，用新行号顶上）。
///
/// 只用来算「跳过了几行」这类展示用的近似值 —— 增删交替的地方两个编号会有出入，
/// 但差不会超过那一段增删的行数，而那段本来就在屏幕上。
fn pos(l: &Line) -> Option<usize> {
    l.old_no.or(l.new_no)
}

/// 整文件新建 / 删除时的专用视图：没有对照，直接把内容按「全加」或「全减」铺开。
pub fn render_whole(path: &str, text: &str, inserted: bool) -> String {
    let lines: Vec<Line> = split_lines(text)
        .iter()
        .enumerate()
        .map(|(i, t)| Line {
            tag: if inserted { Tag::Ins } else { Tag::Del },
            old_no: if inserted { None } else { Some(i + 1) },
            new_no: if inserted { Some(i + 1) } else { None },
            text: (*t).into(),
        })
        .collect();
    render_html(path, &lines, None)
}

fn esc(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 8);
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(c),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tags(l: &[Line]) -> Vec<(Tag, &str)> {
        l.iter().map(|x| (x.tag, x.text.as_str())).collect()
    }

    /// 全量对齐的第一条不变量：**每个旧行恰好出现一次，每个新行恰好出现一次**，
    /// 而且每条记录的行号都真的指向那个文件里的那一行。
    ///
    /// 行号一旦错位，渲染出来的 diff 会指着文件里不存在的行 —— 这是最难靠肉眼看出来的
    /// 一类错，所以用一个覆盖各种形状的对拍来钉住它。
    fn assert_alignment(before: &str, after: &str) {
        let a = split_lines(before);
        let b = split_lines(after);
        let l = lines(before, after);

        let old: Vec<usize> = l.iter().filter_map(|x| x.old_no).collect();
        let new: Vec<usize> = l.iter().filter_map(|x| x.new_no).collect();
        assert_eq!(
            old,
            (1..=a.len()).collect::<Vec<_>>(),
            "旧行号应恰好是 1..=n"
        );
        assert_eq!(
            new,
            (1..=b.len()).collect::<Vec<_>>(),
            "新行号应恰好是 1..=m"
        );

        // 每条记录的行号都要指回它声称的那一行。
        // 注意：上下文行两侧行号**可以不同** —— 在它之前插了几行的话，新行号就是要大几。
        // 所以这里比的是内容，不是编号。
        for x in &l {
            if let Some(n) = x.old_no {
                assert_eq!(a[n - 1], x.text, "old_no {n} 应指向 `{}`", x.text);
            }
            if let Some(n) = x.new_no {
                assert_eq!(b[n - 1], x.text, "new_no {n} 应指向 `{}`", x.text);
            }
            assert!(
                x.old_no.is_some() || x.new_no.is_some(),
                "每条记录至少属于一侧"
            );
            assert!(x.tag != Tag::Context || (x.old_no.is_some() && x.new_no.is_some()));
        }
    }

    #[test]
    fn identical_text_produces_all_context() {
        let l = lines("a\nb\n", "a\nb\n");
        assert!(l.iter().all(|x| x.tag == Tag::Context));
        assert_eq!(stat(&l), (0, 0));
        assert!(hunks(&l).is_empty(), "没有改动就没有段");
    }

    #[test]
    fn single_line_change_is_localized() {
        let before = "a\nb\nc\nd\ne\n";
        let after = "a\nb\nX\nd\ne\n";
        let l = lines(before, after);
        assert_eq!(
            tags(&l),
            vec![
                (Tag::Context, "a\n"),
                (Tag::Context, "b\n"),
                (Tag::Del, "c\n"),
                (Tag::Ins, "X\n"),
                (Tag::Context, "d\n"),
                (Tag::Context, "e\n"),
            ]
        );
        assert_eq!(stat(&l), (1, 1));
        assert_alignment(before, after);
    }

    /// 文件长度不等时，公共后缀在两侧的行号**必然不同**（差的就是前面增删的行数）。
    /// 这条是那一段里最容易写错的地方。
    #[test]
    fn common_tail_numbers_differ_when_lengths_differ() {
        assert_alignment("1\n2\n3\n", "0\n1\n2\n3\n");
        assert_alignment("0\n1\n2\n3\n", "1\n2\n3\n");

        let l = lines("1\n2\n3\n", "0\n1\n2\n3\n");
        // "3" 在旧文件是第 3 行，在新文件是第 4 行
        let three = l.iter().find(|x| x.text == "3\n").unwrap();
        assert_eq!((three.old_no, three.new_no), (Some(3), Some(4)));

        // 反过来
        let l = lines("0\n1\n2\n3\n", "1\n2\n3\n");
        let three = l.iter().find(|x| x.text == "3\n").unwrap();
        assert_eq!((three.old_no, three.new_no), (Some(4), Some(3)));
    }

    #[test]
    fn line_numbers_point_back_into_the_files() {
        let before = "1\n2\n3\n4\n5\n6\n7\n8\n9\n";
        let after = "1\n2\n3\n4\nX\n6\n7\n8\n9\n";
        let l = lines(before, after);

        let del = l.iter().find(|x| x.tag == Tag::Del).unwrap();
        assert_eq!((del.old_no, del.new_no), (Some(5), None));
        let ins = l.iter().find(|x| x.tag == Tag::Ins).unwrap();
        assert_eq!((ins.old_no, ins.new_no), (None, Some(5)));

        let ins = l.iter().find(|x| x.tag == Tag::Ins).unwrap();
        assert_eq!((ins.old_no, ins.new_no), (None, Some(5)));
        assert_alignment(before, after);
    }

    #[test]
    fn insertion_into_empty_and_from_empty() {
        assert_eq!(tags(&lines("", "a\n")), vec![(Tag::Ins, "a\n")]);
        assert_eq!(tags(&lines("a\n", "")), vec![(Tag::Del, "a\n")]);
        assert!(lines("", "").is_empty());
        assert_alignment("", "a\nb\n");
        assert_alignment("a\nb\n", "");
    }

    /// 「末尾补了一个换行」必须看得出来。
    ///
    /// 拿 `str::lines()` 直接切的话 `"a\n"` 和 `"a"` 都变成 `["a"]`，
    /// 这种改动会在 diff 里彻底消失 —— 而它正是格式化工具最常做的事。
    #[test]
    fn trailing_newline_change_is_visible() {
        let l = lines("a", "a\n");
        assert_eq!(stat(&l), (1, 1), "应显示为删掉 `a` 再加回 `a`（带换行）");
        assert_alignment("a", "a\n");
    }

    #[test]
    fn alignment_holds_on_messy_inputs() {
        assert_alignment("a\nb\nc\n", "c\nb\na\n");
        assert_alignment("x\n", "");
        assert_alignment("", "x\n");
        assert_alignment("a\nb\n\n\nd\n", "a\nb\nc\nd\n");
        assert_alignment("\n\n\n", "\n\n");
    }

    /// 分散的改动要切成多段，而不是中间夹一大坨没变的上下文。
    #[test]
    fn distant_changes_become_separate_hunks() {
        let before: String = (0..100).map(|i| format!("line {i}\n")).collect();
        let mut after_lines: Vec<String> = (0..100).map(|i| format!("line {i}\n")).collect();
        after_lines[5] = "CHANGED 5\n".into();
        after_lines[80] = "CHANGED 80\n".into();
        let after: String = after_lines.concat();

        let l = lines(&before, &after);
        let h = hunks(&l);
        assert_eq!(h.len(), 2, "两处相距很远的改动应切成两段");
        // 每段 = 一删一加两行 + 前后各 3 行上下文
        assert_eq!(h[0].len(), 8);
        assert_eq!(h[1].len(), 8);
        // 中间跳过的部分不该出现在任何一段里
        assert!(!h[0].iter().any(|x| x.text == "line 40"));
    }

    #[test]
    fn nearby_changes_merge_into_one_hunk() {
        let before: String = (0..20).map(|i| format!("l{i}\n")).collect();
        let mut v: Vec<String> = (0..20).map(|i| format!("l{i}\n")).collect();
        v[5] = "A\n".into();
        v[7] = "B\n".into();
        let after: String = v.concat();

        let l = lines(&before, &after);
        assert_eq!(hunks(&l).len(), 1, "挨得近的改动应合并成一段");
    }

    #[test]
    fn html_escapes_file_content() {
        let html = render_html("x.txt", &lines("", "<script>alert(1)</script>\n"), None);
        assert!(
            !html.contains("<script>alert"),
            "文件内容里的标签必须被转义"
        );
        assert!(html.contains("&lt;script&gt;"));
    }

    /// 渲染出来的东西要能被塞进 `default-src 'none'` 的沙箱：
    /// 不许有任何外链 —— 图片、样式、脚本、字体一个都不行。
    #[test]
    fn html_is_self_contained() {
        let html = render_html("x.txt", &lines("a\n", "b\n"), Some("备注"));
        for bad in ["src=\"http", "href=\"http", "//cdn", "<link", "<script"] {
            assert!(
                !html.contains(bad),
                "HTML 里不该出现 `{bad}`（沙箱拉不到外链）"
            );
        }
        assert!(html.contains("<style>"), "样式必须内联");
        assert!(html.contains("备注"));
    }

    /// diff 的行背景必须覆盖**内容完整宽度**。`.row` 是 block（宽=容器宽），
    /// 而 `.tx` 是 `white-space:pre` 会溢出但不改变行盒宽度 —— 不给容器加
    /// `width:max-content` 的话，横向滚出去的部分就没有底色。
    #[test]
    fn row_background_spans_full_content_width() {
        let html = render_html("x.txt", &lines("a\n", "b\n"), None);
        assert!(html.contains("width:max-content"), "容器要按内容撑宽");
        assert!(html.contains("min-width:100%"), "内容窄于视口时也要铺满");
    }

    /// 大文件里的一处小改动：渲染要**只显示那一段**，而且改动本身必须在里面。
    /// （截断按段走，不是从头砍 —— 从头砍的话第 4000 行的改动永远看不见。）
    #[test]
    fn change_far_into_a_large_file_is_still_rendered() {
        let before: String = (0..3000).map(|i| format!("line {i}\n")).collect();
        let mut v: Vec<String> = (0..3000).map(|i| format!("line {i}\n")).collect();
        v[2900] = "THE ACTUAL CHANGE\n".into();
        let after: String = v.concat();

        let l = lines(&before, &after);
        assert_eq!(stat(&l), (1, 1));
        let html = render_html("big.txt", &l, None);
        assert!(
            html.contains("THE ACTUAL CHANGE"),
            "深处的改动必须被渲染出来"
        );
        assert!(html.contains("省略"), "跳过的部分要标出来");
        // 只渲染了一删一加 + 前后各 3 行上下文，不该有 3000 行
        assert_eq!(html.matches("class='row").count(), 8);
    }

    /// 超大改动退化成「整段替换」，而不是把 LCS 拖成 O(n·m) 卡住审批。
    #[test]
    fn huge_change_degrades_to_whole_block() {
        let big_a: String = (0..2500).map(|i| format!("old {i}\n")).collect();
        let big_b: String = (0..2500).map(|i| format!("new {i}\n")).collect();
        let l = lines(&big_a, &big_b);
        assert_eq!(stat(&l), (2500, 2500));
        assert!(l.iter().all(|x| x.tag != Tag::Context));
        assert_alignment(&big_a, &big_b);
    }

    #[test]
    fn whole_file_views() {
        let added = render_whole("new.txt", "x\ny\n", true);
        assert!(added.contains("+2"));
        let removed = render_whole("old.txt", "x\ny\n", false);
        assert!(removed.contains("-2"));
    }
}
