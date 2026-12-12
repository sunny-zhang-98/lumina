import {staticFile} from 'remotion';
import {FONT} from './theme';

// 中文务必本地加载，否则渲染（无网/无字体环境）会丢字。
// 字体文件放到 public/fonts/，文件名与下面一致即可；缺失时仅告警不影响启动。
// 注意：这里直接用 FontFace API 加载，不额外依赖 @remotion/fonts。
let loaded = false;

const faces: {family: string; file: string; weight: string}[] = [
  {family: 'Source Han Sans SC', file: 'fonts/SourceHanSansSC-Regular.otf', weight: '400'},
  {family: 'Source Han Sans SC', file: 'fonts/SourceHanSansSC-Bold.otf', weight: '700'},
  {family: 'JetBrains Mono', file: 'fonts/JetBrainsMono-Regular.ttf', weight: '400'},
];

export const ensureFonts = () => {
  if (loaded) return;
  loaded = true;
  if (typeof window === 'undefined' || !('FontFace' in window)) return;

  for (const f of faces) {
    try {
      const face = new FontFace(f.family, `url(${staticFile(f.file)})`, {weight: f.weight});
      face.load().then((res) => (document.fonts as unknown as {add: (f: FontFace) => void}).add(res as FontFace)).catch(() => {});
    } catch (e) {
      console.warn('[lumina-video] 字体加载失败，请检查 public/fonts 下文件：', e);
    }
  }
};

export {FONT};
