// 生成 logo.svg：二十面体细分 + 球面法线打光，输出低多边形球
import fs from 'node:fs';

const P = (1 + Math.sqrt(5)) / 2;
const norm = (v) => { const l = Math.hypot(...v); return v.map((x) => x / l); };
const dot = (a, b) => a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
const cross = (a, b) => [a[1]*b[2]-a[2]*b[1], a[2]*b[0]-a[0]*b[2], a[0]*b[1]-a[1]*b[0]];

let V = [
  [0, 1, P], [0, -1, P], [0, 1, -P], [0, -1, -P],
  [1, P, 0], [-1, P, 0], [1, -P, 0], [-1, -P, 0],
  [P, 0, 1], [-P, 0, 1], [P, 0, -1], [-P, 0, -1],
].map(norm);

// 面表按「三条边等长」自动推，避免手抄出错
const edgeLen = (a, b) => Math.hypot(V[a][0]-V[b][0], V[a][1]-V[b][1], V[a][2]-V[b][2]);
const SIDE = edgeLen(0, 4);          // 单位球上的二十面体边长
let F = [];
for (let a = 0; a < 12; a++) {
  for (let b = a + 1; b < 12; b++) {
    for (let c = b + 1; c < 12; c++) {
      if (Math.abs(edgeLen(a, b) - SIDE) < 1e-6 &&
          Math.abs(edgeLen(b, c) - SIDE) < 1e-6 &&
          Math.abs(edgeLen(c, a) - SIDE) < 1e-6) F.push([a, b, c]);
    }
  }
}
// 统一朝外
F = F.map(([a, b, c]) => {
  const n = cross(
    [V[b][0]-V[a][0], V[b][1]-V[a][1], V[b][2]-V[a][2]],
    [V[c][0]-V[a][0], V[c][1]-V[a][1], V[c][2]-V[a][2]]
  );
  const g = [V[a][0]+V[b][0]+V[c][0], V[a][1]+V[b][1]+V[c][1], V[a][2]+V[b][2]+V[c][2]];
  return dot(n, g) < 0 ? [a, c, b] : [a, b, c];
});

// 细分一次 → 80 面
function subdivide(V, F) {
  const mid = new Map();
  const addMid = (a, b) => {
    const k = a < b ? `${a},${b}` : `${b},${a}`;
    if (mid.has(k)) return mid.get(k);
    V.push(norm([
      (V[a][0] + V[b][0]) / 2,
      (V[a][1] + V[b][1]) / 2,
      (V[a][2] + V[b][2]) / 2,
    ]));
    const i = V.length - 1;
    mid.set(k, i);
    return i;
  };
  const NF = [];
  for (const [a, b, c] of F) {
    const ab = addMid(a, b), bc = addMid(b, c), ca = addMid(c, a);
    NF.push([a, ab, ca], [b, bc, ab], [c, ca, bc], [ab, bc, ca]);
  }
  return NF;
}
F = subdivide(V, F);

// 旋转，摆出左上受光的姿态
const rot = (v, ax, ay, az) => {
  let [x, y, z] = v;
  let c = Math.cos(ax), s = Math.sin(ax); [y, z] = [y * c - z * s, y * s + z * c];
  c = Math.cos(ay); s = Math.sin(ay); [x, z] = [x * c + z * s, -x * s + z * c];
  c = Math.cos(az); s = Math.sin(az); [x, y] = [x * c - y * s, x * s + y * c];
  return [x, y, z];
};
const AX = -0.32, AY = 0.42, AZ = 0.24;
V = V.map((v) => rot(v, AX, AY, AZ));

const CX = 165, CY = 167, R = 155;
const L = norm([-0.55, 0.70, 0.45]);        // 主光：左上
const H = norm([L[0], L[1], L[2] + 1]);     // 半程向量

const DARK = [40, 45, 92];                  // #282d5c
const MID = [124, 132, 174];                // #7c84ae
const HI = [240, 243, 255];                 // #f0f3ff

const mix = (a, b, t) => a.map((x, i) => x + (b[i] - x) * t);
const clamp = (x, a, b) => Math.max(a, Math.min(b, x));

const faces = F.map(([a, b, c]) => {
  const p = [V[a], V[b], V[c]];
  const g = norm([
    (p[0][0] + p[1][0] + p[2][0]) / 3,
    (p[0][1] + p[1][1] + p[2][1]) / 3,
    (p[0][2] + p[1][2] + p[2][2]) / 3,
  ]);
  const d = clamp(dot(g, L), 0, 1);
  const lum = clamp(0.10 + Math.pow(d, 1.7), 0, 1);
  let col = lum < 0.70 ? mix(DARK, MID, lum / 0.70) : mix(MID, HI, (lum - 0.70) / 0.30);
  const spec = Math.pow(clamp(dot(g, H), 0, 1), 14) * 0.55;
  col = col.map((x) => clamp(Math.round(x + spec * 255), 0, 255));
  return { z: g[2], pts: p.map((v) => [CX + v[0] * R, CY - v[1] * R]), col };
});

// 远的先画
faces.sort((a, b) => a.z - b.z);

const rgb = (c) => `rgb(${c[0]},${c[1]},${c[2]})`;
const poly = faces.map((f) =>
  `    <path d="M${f.pts.map((p) => `${p[0].toFixed(1)} ${p[1].toFixed(1)}`).join(' L')} Z" fill="${rgb(f.col)}"/>`
).join('\n');

const svg = `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 330 333" width="330" height="333" role="img" aria-label="Lumina">
  <defs>
    <radialGradient id="soft" cx="0.34" cy="0.24" r="0.5">
      <stop offset="0" stop-color="#ffffff" stop-opacity="0.5"/>
      <stop offset="0.6" stop-color="#ffffff" stop-opacity="0.1"/>
      <stop offset="1" stop-color="#ffffff" stop-opacity="0"/>
    </radialGradient>
    <radialGradient id="dim" cx="0.76" cy="0.84" r="0.62">
      <stop offset="0" stop-color="#0a0f30" stop-opacity="0.4"/>
      <stop offset="1" stop-color="#0a0f30" stop-opacity="0"/>
    </radialGradient>
  </defs>
  <g stroke="#ffffff" stroke-opacity="0.06" stroke-width="0.6">
${poly}
  </g>
  <rect width="330" height="333" fill="url(#soft)"/>
  <rect width="330" height="333" fill="url(#dim)"/>
</svg>
`;

fs.writeFileSync(new URL('../public/logo.svg', import.meta.url), svg);
console.log('faces', F.length, 'verts', V.length, 'side', SIDE.toFixed(3), 'bytes', svg.length);
