# lumina-video

Lumina 功能讲解视频，用 Remotion 以代码动画方式制作。

## 快速开始

```bash
cd lumina-video
npm install
npm run studio      # 浏览器实时预览（推荐调试用）
npm run render      # 输出 out/main.mp4
```

单独渲染一个章节：

```bash
npx remotion render SopFlow out/sopflow.mp4
```

## 目录

```
public/
  audio/    TTS 配音，按章节命名，如 01-intro.mp3
  fonts/    中文字体（SourceHanSansSC-Regular.otf 等），务必本地放
  shots/    真实 UI 截图，如 ctx-manual.png
src/
  index.ts         入口，registerRoot
  Root.tsx         注册 Main + 每个章节 Composition
  Main.tsx         主片，按 timeline 用 Sequence 拼接 + 挂音频
  timeline.ts      章节表：id / 音频 / 时长。改时长只改这里
  theme.ts         颜色、字号、间距、缓动 唯一来源
  fonts.ts         字体加载
  components/      可复用积木（Scene/FadeIn/NodeCard/FlowEdge/Shot）
  scenes/          每章节一个组件，索引对应讲解视频脚本
```

## 迭代流程

1. 配音先行：TTS 出音频 → 放 `public/audio/`
2. 更新 `timeline.ts` 中每章的 `seconds`（用真实音频时长）和 `audio` 路径
3. 截图：跑起真实前端，截关键界面 → 放 `public/shots/`
4. 逐章节在 Studio 里调，`npm run render` 出片

## 注意

- 中文字体必须本地加载，否则渲染丢字。
- `out/` 不入库。
- Remotion 商用授权：团队 >3 人需购买 license。
