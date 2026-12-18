import { describe, expect, it } from 'vitest'
import { renderToolTemplate, renderToolText } from '@/utils/toolTemplate'

describe('renderToolTemplate', () => {
  it('{% for %} 遍历数组，循环体内按 {{ row.x }} 取字段', () => {
    const html = renderToolTemplate(
      '<ul>{% for row in lines %}<li class="{{ row.cls }}">{{ row.text }}</li>{% endfor %}</ul>',
      { lines: [{ cls: 'ins', text: 'a' }, { cls: 'del', text: 'b' }] },
    )
    expect(html).toBe('<ul><li class="ins">a</li><li class="del">b</li></ul>')
  })

  it('{% for %} 遍历标量数组：{{ item }} 直接插值', () => {
    const html = renderToolTemplate('{% for l in lines %}<div>{{ l }}</div>{% endfor %}', {
      lines: ['a', 'b'],
    })
    expect(html).toBe('<div>a</div><div>b</div>')
  })

  it('{% if %} 与 {% for %} 嵌套：空列表不渲染', () => {
    const tpl = '{% if lines %}{% for r in lines %}<b>{{ r.t }}</b>{% endfor %}{% endif %}'
    expect(renderToolTemplate(tpl, { lines: [{ t: 'x' }] })).toBe('<b>x</b>')
    expect(renderToolTemplate(tpl, { lines: [] })).toBe('')
  })

  it('插值做 HTML 转义：模板与数据都不可信', () => {
    const html = renderToolTemplate('<p>{{ text }}</p>', { text: '<script>alert(1)</script>' })
    expect(html).toBe('<p>&lt;script&gt;alert(1)&lt;/script&gt;</p>')
  })

  it('缺字段 / 缺列表都是空串，不抛', () => {
    expect(renderToolTemplate('{{ a.b.c }}', {})).toBe('')
    expect(renderToolTemplate('{% for x in nope %}{{ x }}{% endfor %}', {})).toBe('')
  })
})

describe('renderToolText', () => {
  it('不转义（交给 Vue 文本插值）', () => {
    expect(renderToolText('{{ t }}', { t: '<b>' })).toBe('<b>')
  })
})
