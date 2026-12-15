// 极简语法着色：一行代码 → 一串着色片段。
//
// 只做到「看得懂」的程度：字符串、注释、关键字各一色，其余按正文。
// 不做 AST，不做多行状态（模板串跨行会断色，演示够用）。
//
// 原本这套逻辑长在 PolicyEditor 里，VSCodePanel 也要显示代码，
// 抽出来共用，按 lang 选关键字表和分词规则。

import React from 'react';
import {COLOR} from '../theme';

export type Lang = 'lua' | 'ts';

const KEYWORDS: Record<Lang, Set<string>> = {
  lua: new Set([
    'function',
    'if',
    'then',
    'else',
    'elseif',
    'end',
    'return',
    'local',
    'for',
    'in',
    'do',
    'not',
    'and',
    'or',
    'nil',
  ]),
  ts: new Set([
    'import',
    'from',
    'export',
    'const',
    'let',
    'var',
    'function',
    'return',
    'type',
    'interface',
    'if',
    'else',
    'for',
    'of',
    'in',
    'new',
    'async',
    'await',
    'class',
    'extends',
    'default',
    'this',
    'true',
    'false',
    'null',
    'undefined',
  ]),
};

/** 捕获组 1 字符串 / 2 注释 / 3 单词 / 4 空白 / 5 符号 */
const RE: Record<Lang, RegExp> = {
  lua: /("(?:[^"\\]|\\.)*")|(--.*$)|(\b[A-Za-z_][A-Za-z0-9_]*\b)|(\s+)|([^\sA-Za-z0-9_"]+)/g,
  ts: /("(?:[^"\\]|\\.)*"|'(?:[^'\\]|\\.)*'|`(?:[^`\\]|\\.)*`)|\/\/.*$|(\b[A-Za-z_$][A-Za-z0-9_$]*\b)|(\s+)|([^\sA-Za-z0-9_$"']+)/g,
};

export const tokenize = (
  line: string,
  lang: Lang = 'lua',
): React.ReactNode[] => {
  const re = RE[lang];
  re.lastIndex = 0;

  const out: React.ReactNode[] = [];
  let m: RegExpExecArray | null;
  let k = 0;

  while ((m = re.exec(line)) !== null) {
    // 零宽匹配兜底，避免死循环
    if (m[0] === '') {
      re.lastIndex++;
      continue;
    }

    const [raw, str, comment, word] = m;
    const color = str
      ? COLOR.accentGreen
      : comment
        ? COLOR.textFaint
        : word
          ? KEYWORDS[lang].has(word)
            ? COLOR.accentPurple
            : COLOR.text
          : COLOR.textDim;

    out.push(
      <span key={k++} style={{color}}>
        {raw}
      </span>,
    );
  }

  return out;
};
