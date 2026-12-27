/**
 * JSON Forms 的 Element Plus 渲染器集合。
 *
 * 覆盖：string / multiline / number / integer / boolean / enum / oneOf-enum /
 *       array（primitive 与 object）/ object，以及 VerticalLayout / Group。
 * 每个渲染器都走 `useJsonFormsXxxControl`，所以数据读写、校验、visible 全跟 JSON Forms 走。
 */
import { defineComponent, h, computed, type PropType } from 'vue'
import {
  useJsonFormsControl,
  useJsonFormsEnumControl,
  useJsonFormsOneOfEnumControl,
  useJsonFormsArrayControl,
  useJsonFormsLayout,
  rendererProps,
  DispatchRenderer,
} from '@jsonforms/vue'
import {
  rankWith,
  isStringControl,
  and,
  isMultiLineControl,
  isNumberControl,
  isIntegerControl,
  isBooleanControl,
  isEnumControl,
  isOneOfEnumControl,
  isObjectControl,
  isLayout,
  uiTypeIs,
  schemaTypeIs,
  Resolve,
  composePaths,
  createDefaultValue,
  Generate,
} from '@jsonforms/core'
import {
  ElForm,
  ElFormItem,
  ElInput,
  ElInputNumber,
  ElSwitch,
  ElSelect,
  ElOption,
  ElButton,
  ElCard,
  ElTag,
} from 'element-plus'
import 'element-plus/es/components/form/style/css'
import 'element-plus/es/components/form-item/style/css'
import 'element-plus/es/components/input/style/css'
import 'element-plus/es/components/input-number/style/css'
import 'element-plus/es/components/switch/style/css'
import 'element-plus/es/components/select/style/css'
import 'element-plus/es/components/option/style/css'
import 'element-plus/es/components/button/style/css'
import 'element-plus/es/components/card/style/css'
import 'element-plus/es/components/tag/style/css'

// ── 公共外壳 ────────────────────────────────────────────────────────────────

/** 所有控件共用：label + required + 错误提示。 */
function formItemProps(control: {
  label?: string
  required?: boolean
  errors?: string
  id?: string
}) {
  return {
    label: control.label,
    required: control.required,
    error: control.errors,
    prop: control.id,
    labelWidth: '110px',
  }
}

/**
 * 把 `useJsonFormsControl` 的返回包成「一个控件 + 变更回调」。
 * 每个渲染器都只需要 3 样：control / handleChange / onChange。
 */
function useElControl(props: Record<string, unknown>) {
  const input = useJsonFormsControl(props as never)
  const onChange = (v: unknown) => input.handleChange(input.control.value.path, v)
  return { input, onChange }
}

// ── string ────────────────────────────────────────────────────────────────

const StringRenderer = defineComponent({
  name: 'ElStringRenderer',
  props: { ...rendererProps() },
  setup(props) {
    const { input, onChange } = useElControl(props)
    return () =>
      h(
        ElFormItem,
        { ...formItemProps(input.control.value), style: 'margin-bottom: 12px' },
        {
          default: () =>
            h(ElInput, {
              modelValue: input.control.value.data ?? '',
              'onUpdate:modelValue': (v: string) => onChange(v || undefined),
              disabled: !input.control.value.enabled,
              clearable: true,
              placeholder: input.control.value.description ?? '',
            }),
        },
      )
  },
})

const MultilineRenderer = defineComponent({
  name: 'ElMultilineRenderer',
  props: { ...rendererProps() },
  setup(props) {
    const { input, onChange } = useElControl(props)
    return () =>
      h(
        ElFormItem,
        { ...formItemProps(input.control.value), style: 'margin-bottom: 12px' },
        {
          default: () =>
            h(ElInput, {
              modelValue: input.control.value.data ?? '',
              'onUpdate:modelValue': (v: string) => onChange(v || undefined),
              type: 'textarea',
              autosize: { minRows: 3, maxRows: 12 },
              disabled: !input.control.value.enabled,
              placeholder: input.control.value.description ?? '',
            }),
        },
      )
  },
})

// ── number / integer ──────────────────────────────────────────────────────

function makeNumberRenderer(name: string) {
  return defineComponent({
    name,
    props: { ...rendererProps() },
    setup(props) {
      const { input, onChange } = useElControl(props)
      return () =>
        h(
          ElFormItem,
          { ...formItemProps(input.control.value), style: 'margin-bottom: 12px' },
          {
            default: () =>
              h(ElInputNumber, {
                modelValue:
                  typeof input.control.value.data === 'number'
                    ? input.control.value.data
                    : undefined,
                'onUpdate:modelValue': (v: number | undefined) =>
                  onChange(v === null ? undefined : v),
                disabled: !input.control.value.enabled,
                controlsPosition: 'right',
              }),
          },
        )
    },
  })
}

// ── boolean ────────────────────────────────────────────────────────────────

const BooleanRenderer = defineComponent({
  name: 'ElBooleanRenderer',
  props: { ...rendererProps() },
  setup(props) {
    const { input, onChange } = useElControl(props)
    return () =>
      h(
        ElFormItem,
        { ...formItemProps(input.control.value), style: 'margin-bottom: 12px' },
        {
          default: () =>
            h(ElSwitch, {
              modelValue: Boolean(input.control.value.data),
              'onUpdate:modelValue': (v: unknown) => onChange(Boolean(v)),
              disabled: !input.control.value.enabled,
            }),
        },
      )
  },
})

// ── enum ───────────────────────────────────────────────────────────────────

const EnumRenderer = defineComponent({
  name: 'ElEnumRenderer',
  props: { ...rendererProps() },
  setup(props) {
    const input = useJsonFormsEnumControl(props as never)
    const options = computed(() => {
      const s = input.control.value.schema
      return (s.enum ?? s.const ?? []).map((v: unknown) => ({ value: v, label: String(v) }))
    })
    const onChange = (v: unknown) => input.handleChange(input.control.value.path, v)
    return () =>
      h(
        ElFormItem,
        { ...formItemProps(input.control.value), style: 'margin-bottom: 12px' },
        {
          default: () =>
            h(
              ElSelect,
              {
                modelValue: input.control.value.data as string | number | undefined,
                'onUpdate:modelValue': onChange,
                disabled: !input.control.value.enabled,
                clearable: true,
                style: 'width: 100%',
              },
              () => options.value.map((o: { value: unknown; label: string }) => h(ElOption, { key: o.label, value: o.value as string | number, label: o.label })),
            ),
        },
      )
  },
})

const OneOfEnumRenderer = defineComponent({
  name: 'ElOneOfEnumRenderer',
  props: { ...rendererProps() },
  setup(props) {
    const input = useJsonFormsOneOfEnumControl(props as never)
    const options = computed(() => {
      const s = input.control.value.schema
      return (s.oneOf ?? []).map((o: { const?: unknown; title?: string }) => ({
        value: o.const,
        label: o.title ?? String(o.const),
      }))
    })
    const onChange = (v: unknown) => input.handleChange(input.control.value.path, v)
    return () =>
      h(
        ElFormItem,
        { ...formItemProps(input.control.value), style: 'margin-bottom: 12px' },
        {
          default: () =>
            h(
              ElSelect,
              {
                modelValue: input.control.value.data as string | number | undefined,
                'onUpdate:modelValue': onChange,
                disabled: !input.control.value.enabled,
                clearable: true,
                style: 'width: 100%',
              },
              () => options.value.map((o: { value: unknown; label: string }) => h(ElOption, { key: o.label, value: o.value as string | number, label: o.label })),
            ),
        },
      )
  },
})

// ── object ────────────────────────────────────────────────────────────────

const ObjectRenderer = defineComponent({
  name: 'ElObjectRenderer',
  props: { ...rendererProps() },
  setup(props) {
    const { input } = useElControl(props)
    const value = computed(() => input.control.value)
    return () =>
      h(
        ElCard,
        {
          shadow: 'never',
          style: 'margin-bottom: 12px',
          bodyStyle: 'padding: 12px',
        },
        {
          header: () =>
            h('span', { style: 'font-size: 12px; color: var(--ds-text-dim)' }, value.value.label ?? ''),
          default: () =>
            h(DispatchRenderer, {
              schema: value.value.schema,
              uischema: value.value.uischema,
              path: value.value.path,
              renderers: value.value.renderers,
              cells: value.value.cells,
              enabled: value.value.enabled,
            }),
        },
      )
  },
})

// ── array ────────────────────────────────────────────────────────────────

const ArrayRenderer = defineComponent({
  name: 'ElArrayRenderer',
  props: { ...rendererProps() },
  setup(props) {
    const input = useJsonFormsArrayControl(props as never)
    const c = computed(() => input.control.value)
    const items = computed(() => (Array.isArray(c.value.data) ? c.value.data : []))
    /** 数组元素（items schema）的子 uischema —— 由 Generate 生成，不手写 scope。 */
    const childUi = computed(() =>
      Generate.uiSchema(c.value.schema, undefined, undefined, c.value.rootSchema),
    )
    const add = () => {
      input.addItem(
        c.value.path,
        createDefaultValue(c.value.schema, c.value.rootSchema),
      )()
    }
    return () =>
      h(
        ElFormItem,
        {
          label: c.value.label,
          required: c.value.required,
          error: c.value.errors,
          labelWidth: '110px',
          style: 'margin-bottom: 12px',
        },
        {
          default: () => {
            const rows = items.value.map((_, i) =>
              h(
                'div',
                {
                  key: i,
                  style: 'display: flex; gap: 8px; align-items: flex-start; margin-bottom: 6px',
                },
                [
                  h('div', { style: 'flex: 1; min-width: 0' }, [
                    h(DispatchRenderer, {
                      schema: c.value.schema,
                      uischema: childUi.value,
                      path: composePaths(c.value.path, `${i}`),
                      renderers: c.value.renderers,
                      cells: c.value.cells,
                      enabled: c.value.enabled,
                    }),
                  ]),
                  h(
                    ElButton,
                    {
                      size: 'small',
                      type: 'danger',
                      text: true,
                      disabled: !c.value.enabled,
                      onClick: () => input.removeItems?.(c.value.path, [i])(),
                    },
                    () => '×',
                  ),
                ],
              ),
            )
            return [
              ...rows,
              items.value.length === 0
                ? h(
                    'div',
                    { style: 'font-size: 12px; color: var(--ds-text-dim); margin-bottom: 6px' },
                    '暂无数据',
                  )
                : null,
              h(ElButton, { size: 'small', disabled: !c.value.enabled, onClick: add }, () => '＋ 添加'),
            ]
          },
        },
      )
  },
})

// ── layout ────────────────────────────────────────────────────────────────

const VerticalLayoutRenderer = defineComponent({
  name: 'ElVerticalLayoutRenderer',
  props: { ...rendererProps() },
  setup(props) {
    const input = useJsonFormsLayout(props as never)
    const c = computed(() => input.layout.value)
    return () =>
      c.value.visible === false
        ? null
        : h(
            'div',
            {
              style: 'display: flex; flex-direction: column; gap: 4px',
            },
            (c.value.uischema.elements ?? []).map((el: any, i: number) =>
              h(DispatchRenderer, {
                key: i,
                schema: c.value.schema,
                uischema: el,
                path: c.value.path,
                renderers: c.value.renderers,
                cells: c.value.cells,
                enabled: c.value.enabled,
              }),
            ),
          )
  },
})

// ── i18n ──────────────────────────────────────────────────────────────────

/**
 * 给 `<JsonForms>` 传的 `:i18n`：把 AJV 的原始英文错误翻成中文。
 * `translateError(error, t, uischema)` → 返回 string | undefined。
 */
export const elJsonFormsI18n = {
  locale: 'zh',
  translateError: (error: { keyword?: string; message?: string; parentSchema?: unknown }) => {
    if (error.keyword === 'required') {
      const m = /must have required property '(.+?)'/.exec(error.message ?? '')
      if (m) return `必填项：${m[1]}`
      return '必填项未填'
    }
    if (error.keyword === 'type') {
      const m = /must be (\w+)/.exec(error.message ?? '')
      if (m) return `类型应为 ${m[1]}`
    }
    if (error.keyword === 'enum') return '不在可选值范围内'
    if (error.keyword === 'additionalProperties') return '不允许的额外字段'
    return error.message ?? '校验失败'
  },
}

// ── 导出 ──────────────────────────────────────────────────────────────────

export const elRenderers = [
  { tester: rankWith(2, schemaTypeIs('array')), renderer: ArrayRenderer },
  { tester: rankWith(2, isObjectControl), renderer: ObjectRenderer },
  { tester: rankWith(3, and(isStringControl, isMultiLineControl)), renderer: MultilineRenderer },
  { tester: rankWith(1, isStringControl), renderer: StringRenderer },
  { tester: rankWith(1, isNumberControl), renderer: makeNumberRenderer('ElNumberRenderer') },
  { tester: rankWith(1, isIntegerControl), renderer: makeNumberRenderer('ElIntegerRenderer') },
  { tester: rankWith(1, isBooleanControl), renderer: BooleanRenderer },
  { tester: rankWith(1, isOneOfEnumControl), renderer: OneOfEnumRenderer },
  { tester: rankWith(1, isEnumControl), renderer: EnumRenderer },
  { tester: rankWith(2, uiTypeIs('VerticalLayout')), renderer: VerticalLayoutRenderer },
  {
    tester: rankWith(2, uiTypeIs('Group')),
    renderer: defineComponent({
      name: 'ElGroupRenderer',
      props: { ...rendererProps() },
      setup(props) {
        const input = useJsonFormsLayout(props as never)
        const c = computed(() => input.layout.value)
        return () =>
          h(
            ElCard,
            { shadow: 'never', style: 'margin-bottom: 12px', bodyStyle: 'padding: 12px' },
            {
              header: () => h('span', { style: 'font-size: 12px' }, (c.value.uischema as { label?: string }).label ?? ''),
              default: () =>
                (c.value.uischema.elements ?? []).map((el: any, i: number) =>
                  h(DispatchRenderer, {
                    key: i,
                    schema: c.value.schema,
                    uischema: el,
                    path: c.value.path,
                    renderers: c.value.renderers,
                    cells: c.value.cells,
                    enabled: c.value.enabled,
                  }),
                ),
            },
          )
      },
    }),
  },
]
