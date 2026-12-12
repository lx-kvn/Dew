// 實驗 05 的資源回收筒圖示：在 Affinity 的「腳本」裡跑（Affinity MCP 的 execute_script）。
// 先設 globalThis.DEW_FULL = true／false 再 require 這支檔案，會新開一份 1024 px、sRGB 的文件，
// 畫完後在桌面的 Dew-icons-tmp 資料夾存成 trash_full／trash_empty 的 .png（512 px）和 .af。
// globalThis.DEW_MULTIPLY 給「色彩增值」混合模式：require('affinity:common').BlendMode.Multiply。沒給就用一般混合。
// 陰影的數值有照使用者在 Affinity 裡手調過的結果（大半徑、低透明度）。
const FULL = globalThis.DEW_FULL === true;
const { Document, NewDocumentOptions, FileExportOptions, FileExportArea } = require('/document.js');
const { AddChildNodesCommandBuilder, DocumentCommand } = require('/commands.js');
const { RGBA8, Gradient, ColourProfile } = require('/colours.js');
const { FillDescriptor, GradientFill, GradientFillType } = require('/fills.js');
const { CurveBuilder, PolyCurve, Transform } = require('/geometry.js');
const { PolyCurveNodeDefinition, NodeChildType } = require('/nodes.js');
const { LineStyleDescriptor } = require('/linestyle.js');
const { Selection } = require('/selections.js');
const { InnerShadowLayerEffect, GaussianBlurLayerEffect } = require('/layereffects.js');

const o = NewDocumentOptions.createDefault();
o.units = require('affinity:common').UnitType.Pixel; o.width = 1024; o.height = 1024; o.dpi = 72; o.isTransparentBackground = true;
o.colourProfile = ColourProfile.find('sRGB IEC61966-2.1');
const doc = Document.createFromOptions(o);

let seed = FULL ? 7 : 3;
const rnd = () => { seed = (seed * 16807) % 2147483647; return (seed - 1) / 2147483646; };
const lerp = (a, b, t) => a + (b - a) * t;

function poly(pts) {
  const b = CurveBuilder.create(); b.beginXY(pts[0][0], pts[0][1]);
  for (let i = 1; i < pts.length; i++) b.lineToXY(pts[i][0], pts[i][1]);
  b.close(); const p = PolyCurve.create(); p.addCurve(b.createCurve()); return p;
}
function polyN(list) {
  const p = PolyCurve.create();
  for (const pts of list) {
    const b = CurveBuilder.create(); b.beginXY(pts[0][0], pts[0][1]);
    for (let i = 1; i < pts.length; i++) b.lineToXY(pts[i][0], pts[i][1]);
    b.close(); p.addCurve(b.createCurve());
  }
  return p;
}
function grad(stops, tr) {
  const g = Gradient.create(stops.map(([p, c]) => ({ colour: RGBA8(c[0], c[1], c[2], c[3] ?? 255), position: p })));
  return FillDescriptor.create(GradientFill.create(g, GradientFillType.Linear), false, tr, undefined, false);
}
const hGrad = (x0, x1, y) => new Transform(x1 - x0, 0, x0, 0, x1 - x0, y);   // (0,0)->(1,0) maps to x0..x1
const vGrad = (y0, y1, x) => new Transform(0, -(y1 - y0), x, y1 - y0, 0, y0); // (0,0)->(1,0) maps to y0..y1
function add(pts, fill, stroke, weight) {
  const def = PolyCurveNodeDefinition.create(Array.isArray(pts[0][0]) ? polyN(pts) : poly(pts), fill,
    stroke ? FillDescriptor.createSolid(stroke) : FillDescriptor.createNone(),
    LineStyleDescriptor.createDefault(weight || 0), FillDescriptor.createNone());
  const bld = AddChildNodesCommandBuilder.create(); bld.addPolyCurveNode(def);
  doc.executeCommand(bld.createCommand(true, NodeChildType.Main));
  const node = doc.selection.nodes.first;
  if (collect) collect.push(node);
  if (track) track.push(node);
  return node;
}
let collect = null;
let track = null;   // 正在畫的這團紙的圖層，畫完會包成一個群組
// 把幾個圖層包成群組並取名（紙團一團一個群組，方便在 Affinity 裡分開調）
function group(nodes, name) {
  const sel = Selection.createEmpty(doc); for (const n of nodes) sel.addNode(n);
  doc.executeCommand(DocumentCommand.createGroupNodes(sel));
  const g = doc.selection.nodes.first;
  doc.executeCommand(DocumentCommand.createSetDescription(Selection.create(doc, g), name));
  return g;
}
const solid = (r, g, b, a) => FillDescriptor.createSolid(RGBA8(r, g, b, a ?? 255));
function ell(cx, cy, rx, ry, t0 = 0, t1 = Math.PI * 2, n = 160) {
  const pts = []; for (let i = 0; i <= n; i++) { const t = lerp(t0, t1, i / n); pts.push([cx + rx * Math.cos(t), cy + ry * Math.sin(t)]); } return pts;
}
function blur(nodes, r) {
  const sel = Selection.createEmpty(doc); for (const n of nodes) sel.addNode(n);
  const e = GaussianBlurLayerEffect.create(); e.enabled = true; e.radius = r; e.preserveAlpha = false;
  doc.executeCommand(DocumentCommand.createSetGaussianBlurLayerEffect(sel, e));
}
// 腳本裡的角度是弧度，π/2 才是往正下方偏移（介面上顯示 270°，兩邊的角度方向相反）。
// 光從正上方來，全部陰影都往下。
const DOWN = Math.PI / 2;
function innerShadow(node, r, off, op, blend) {
  const e = InnerShadowLayerEffect.create(); e.enabled = true; e.colour = RGBA8(40, 45, 55, 255);
  e.opacity = op; e.radius = r; e.offset = off; e.angle = DOWN; e.intensity = 0;
  if (blend) e.blendMode = blend;
  doc.executeCommand(DocumentCommand.createSetInnerShadowLayerEffect(Selection.create(doc, node), e));
}

// ---- 幾何：轉出來的桶子，一圈一圈的圓疊起來 ----
// 2026-12-13 使用者覺得跟 App 圖示並排太瘦（寬高比 0.73），照 macOS 的垃圾桶改胖：
// 寬 ×1.15、整體 ×1.1；桶身是直線往下收；底部圓角大很多（約桶口寬的兩成）。
const cx = 512, cyT = 150, rxT = 381, ryT = 80, LIP = 7;
// 桶口的環：左右寬 RIM、前後厚 RIM_Y。照透視算前後只剩 5 px，縮到圖示大小就看不到，
// 所以前後故意加厚；前後兩邊一樣厚。
const rxO = rxT + LIP, ryO = ryT + 4, RIM = 24, RIM_Y = 12;
const rxI = rxO - RIM, ryI = ryO - RIM_Y;
const ringFill = () => grad([[0, [252, 252, 253]], [0.5, [228, 231, 235]], [1, [252, 252, 253]]], vGrad(cyT - ryO, cyT + ryO, cx));   // 桶口
// 桶子的側面輪廓（半徑對深度）：桶身從桶口最外緣 rxO 直線收到 rxB（約 0.8 倍），接著是半徑 CR 的
// 大圓角，收到底面（半徑 rxF）。桶身要從 rxO 接下去：從 rxT 開始的話，桶口外緣往內彎，
// 桶身會在桶口左右兩端底下露出一角（第一次改胖時踩到）。桶身不要做成弧線，會看起來鼓鼓的。
// 斜上方看，每一圈都是 ry = r × E 的橢圓；整個桶子的外形就是這些橢圓疊起來的外框。
const E = ryT / rxT;
const rxB = 305, HW = 630, CR = 150;   // HW 再長，地上的影子會被畫布下緣切掉
const cyB = cyT + HW, ryB = rxB * E;                  // 桶身直的部分到這裡為止
const rxF = rxB - CR, ryF = rxF * E, cyF = cyB;       // 底面：中心在 cyF + CR（地面高度）
const BOTTOM = cyF + CR + ryF;                        // 最低點
const wallR = h => lerp(rxO, rxB, Math.min(1, Math.max(0, h / HW)));
const xAt = (y, side) => cx + side * wallR(y - cyT);
// 外框：每一圈橢圓取點，做凸包，留桶口中線以下那段（從左到右）
const OUTLINE = (() => {
  const pts = [];
  const ring = (h, r) => { for (let i = 0; i < 240; i++) { const t = (i / 240) * Math.PI * 2; pts.push([cx + r * Math.cos(t), cyT + h + r * E * Math.sin(t)]); } };
  for (let i = 0; i <= 160; i++) { const h = (i / 160) * HW; ring(h, wallR(h)); }
  for (let i = 1; i <= 90; i++) { const a = (i / 90) * Math.PI / 2; ring(HW + CR * Math.sin(a), rxB - CR + CR * Math.cos(a)); }
  pts.sort((a, b) => a[0] - b[0] || a[1] - b[1]);
  // 下半個凸包（y 往下為正，所以「下面」是 y 大的那邊）
  const cross = (o, a, b) => (a[0] - o[0]) * (b[1] - o[1]) - (a[1] - o[1]) * (b[0] - o[0]);
  const lower = [];
  for (const p of pts) { while (lower.length >= 2 && cross(lower[lower.length - 2], lower[lower.length - 1], p) >= 0) lower.pop(); lower.push(p); }
  const out = lower.filter(p => p[1] >= cyT - 0.5);
  out[0] = [cx - rxO, cyT]; out[out.length - 1] = [cx + rxO, cyT];
  return out;
})();
function bottomEdge(n = 120, lift = 0) {               // 從左到右，照長度平均取 n + 1 點
  const L = [0];
  for (let i = 1; i < OUTLINE.length; i++) L.push(L[i - 1] + Math.hypot(OUTLINE[i][0] - OUTLINE[i - 1][0], OUTLINE[i][1] - OUTLINE[i - 1][1]));
  const pts = []; let j = 0;
  for (let i = 0; i <= n; i++) {
    const s = (i / n) * L[L.length - 1];
    while (j < L.length - 2 && L[j + 1] < s) j++;
    const t = (s - L[j]) / Math.max(1e-6, L[j + 1] - L[j]);
    pts.push([lerp(OUTLINE[j][0], OUTLINE[j + 1][0], t), lerp(OUTLINE[j][1], OUTLINE[j + 1][1], t) - lift]);
  }
  return pts;
}

// 一團紙：輪廓不規則（有尖角、有凹進去），再用幾條隨機方向的摺痕把它切成大小不一的面，
// 像紙揉過再攤開的樣子；摺痕是交錯的，不是從中心放射。
// 光從正上方來：每一面隨機傾斜，朝上的亮、朝下的暗；最後蓋一層上亮下暗的漸層做出體積。
const INKS = [[60, 95, 160], [170, 75, 70], [70, 125, 100], [70, 76, 88], [70, 76, 88], [190, 140, 70], [120, 85, 150]];
function clipHalf(poly, ax, ay, nx, ny, keep) {
  const side = q => ((q[0] - ax) * nx + (q[1] - ay) * ny) * keep;
  const out = [];
  for (let i = 0; i < poly.length; i++) {
    const a = poly[i], b = poly[(i + 1) % poly.length], sa = side(a), sb = side(b);
    if (sa >= 0) out.push(a);
    if ((sa >= 0) !== (sb >= 0)) { const t = sa / (sa - sb); out.push([lerp(a[0], b[0], t), lerp(a[1], b[1], t)]); }
  }
  return out;
}
function area(poly) { let s = 0; for (let i = 0; i < poly.length; i++) { const a = poly[i], b = poly[(i + 1) % poly.length]; s += a[0] * b[1] - b[0] * a[1]; } return Math.abs(s / 2); }
function paper(px, py, R, soft) {
  const outer = track; track = [];
  const N = 26, rot = rnd() * Math.PI * 2, sy = lerp(0.74, 0.92, rnd());
  const edge = [];
  for (let i = 0; i < N; i++) {
    const t = (i / N) * Math.PI * 2 + (rnd() - 0.5) * 0.12;
    let rr = 1 + 0.065 * Math.sin(2 * t + rot) + (rnd() - 0.5) * 0.11;
    if (rnd() < 0.13) rr *= 1.09;          // 尖角
    else if (rnd() < 0.11) rr *= 0.9;      // 凹進去
    const x = R * rr * Math.cos(t), y = R * rr * Math.sin(t) * sy;
    const c = Math.cos(rot * 0.3), sn = Math.sin(rot * 0.3);
    edge.push([px + x * c - y * sn, py + x * sn + y * c]);
  }
  const roll = rnd();
  const tint = roll < 0.06 ? [250, 243, 220] : roll < 0.13 ? [232, 239, 250] : [247, 248, 250];
  const printed = rnd() < 0.4;
  const shade = v => tint.map(c => Math.max(0, Math.min(255, Math.round(c * v / 240))));
  // 桶口上的紙團底下有一團柔和的影子（往正下），落在後面的紙上，前後才分得出來
  if (!soft) blur([add(ell(px, py + R * 0.3, R * 0.95, R * sy * 0.8), solid(60, 66, 78, 60))], 16);
  add(edge, solid(...shade(228)), soft ? RGBA8(110, 118, 132, 165) : null, soft ? 4.5 : 0);
  // 摺痕：4～6 條隨機方向的線，通過紙團中間附近
  let pieces = [edge];
  const K = 3 + Math.floor(rnd() * 2);
  for (let k = 0; k < K; k++) {
    const a = rnd() * Math.PI, ox = px + (rnd() - 0.5) * R * 0.9, oy = py + (rnd() - 0.5) * R * 0.7;
    const nx = Math.cos(a), ny = Math.sin(a), next = [];
    for (const pc of pieces) {
      const A = clipHalf(pc, ox, oy, nx, ny, 1), B = clipHalf(pc, ox, oy, nx, ny, -1);
      if (A.length >= 3 && B.length >= 3 && area(A) > 60 && area(B) > 60) next.push(A, B); else next.push(pc);
    }
    pieces = next;
  }
  const facets = [];
  for (const pc of pieces) {
    let mx = 0, my = 0; for (const q of pc) { mx += q[0]; my += q[1]; } mx /= pc.length; my /= pc.length;
    const tiltUp = -(my - py) / R;                       // 上半部比較朝上
    const v = Math.max(206, Math.min(252, 234 + tiltUp * 10 + (rnd() - 0.5) * 22));
    let col = shade(v);
    // 印過東西的紙：少數幾面帶一點顏色（照片、色塊、深色的字）
    if (printed && rnd() < 0.3) {
      const ink = INKS[Math.floor(rnd() * INKS.length)], m = lerp(0.18, 0.42, rnd()) * (v / 240);
      col = col.map((c, i) => Math.round(lerp(c, ink[i], m)));
    }
    facets.push(add(pc, solid(...col), soft ? null : RGBA8(170, 175, 185, 40), soft ? 0 : 1));
  }
  if (!soft) blur(facets, 2);
  add(edge, grad([[0, [255, 255, 255, 44]], [0.5, [255, 255, 255, 0]], [1, [70, 78, 92, soft ? 95 : 56]]], vGrad(py - R * sy, py + R * sy, px)));
  const g = group(track, '紙團');
  track = outer; if (track) track.push(g);
  return g;
}

// 1. 地上的影子
// 地上的影子：照一般教的「疊好幾層」做出自然的衰減，不用單一一塊（單一一塊會像墊了一個圓盤）。
// 越貼近桶底的越小、越深、越清楚；越外面的越大、越淡、越模糊。
// 地面高度是桶底圓角的最低點 cyF + CR，真正貼地的是半徑 rxF 的底面（透視後是 rxF × ryF 的橢圓）。
{
  const floorY = cyF + CR;
  const layers = [
    // [往下偏移, 左右半徑, 前後半徑, 不透明度, 模糊]
    [3, rxF + 24, ryF + 8, 40, 10],      // 接觸：貼著底面那一圈，最深、最窄
    [6, rxF + 56, ryF + 17, 30, 18],    // 圓角底下被擋住的光
    [12, rxF + 88, ryF + 26, 18, 30],    // 往外散開
    [30, rxF + 112, ryF + 38, 12, 55],   // 最外面很淡的一層，往前多延伸一點
    // 四層都照貼地的底面（rxF）算，不照桶身（rxB）：圓角加大後底面變小，照 rxB 算的外兩層
    // 會比貼地的地方寬一大圈，在圓角兩側往上冒出灰色的一團（2026-12-13 使用者指出）。
    // 數值等於改胖前使用者看過說可以的那組（當時 rxF = 152）。
  ];
  for (const [dy, rx, ry, a, b] of layers) blur([add(ell(cx, floorY + dy, rx, ry), solid(20, 25, 35, a))], b);
}

// 2. 桶口外圈（整圈）＋ 桶口內側
// 整圈的環（後半圈露在外面；前半圈最後會再用同樣的漸層蓋一次，兩邊接起來沒有縫）
add([ell(cx, cyT, rxO, ryO), ell(cx, cyT, rxI, ryI).reverse()], ringFill());
const inside = add(ell(cx, cyT, rxI, ryI),
  grad([[0, [198, 203, 211, 242]], [0.45, [216, 219, 224, 230]], [1, [226, 230, 235, 230]]], vGrad(cyT - ryI, cyT + ryI, cx)));
// 後緣往下擋住光，在後壁上方留一條影子；半徑要大、淡一點，不然看起來很硬
innerShadow(inside, 50, 20, 0.15, globalThis.DEW_MULTIPLY);
// 後壁隔著霧面透出來的影子
const back = [...ell(cx, cyT + 40, rxI - 20, ryI - 16, 0, Math.PI), ...ell(cx, cyF + CR - 60, rxF + 60, ryF, Math.PI, 0)];   // 下緣跟著桶底的圓角往下，不然桶身中間會透出一條橫線
blur([add(back, solid(105, 112, 124, 80))], 30);

// 3. 滿的：桶身裡面塞滿紙（隔著霧面會模糊看到）
if (FULL) {
  // 桶子變大，紙團跟著放大，縮成圖示時看起來一樣一團一團；桶口那堆（HS）放大少一點，才不會頂出畫布
  const PS = 1.15, HS = 1.08;
  // 桶身裡的紙：格子狀排滿再錯開一點，整批一起模糊（隔著霧面）
  collect = [];
  // 桶身裡的紙：在桶身範圍裡隨機撒點，彼此保持一點距離（不排格子，看起來才不會重複），
  // 大小不一、隨機前後
  const spots = [];
  for (let tries = 0; tries < 4000 && spots.length < 80; tries++) {
    const y = lerp(cyT + 70, cyF + 30, rnd());
    const l = xAt(y, -1) + 70 * PS + 10, r = xAt(y, 1) - 70 * PS - 10;
    const x = lerp(l, r, rnd()), rr = lerp(42, 66, rnd()) * PS;
    if (spots.every(q => Math.hypot(q.x - x, (q.y - y) * 1.15) > (q.r + rr) * 0.62)) spots.push({ x, y, r: rr });
  }
  track = [];
  for (const q of spots) paper(q.x, q.y, q.r, true);
  blur(collect, 6); collect = null;
  const innerPapers = track; track = null;
  group(innerPapers, '桶身裡的紙');

  // 桶口堆出來的紙：在桶口的橢圓裡排成一排一排（後面先畫），中間堆高，
  // 再在上面補一層，看起來是堆成小山，不會空出一大塊
  const heap = [];
  const rows = 4;
  for (let j = 0; j < rows; j++) {
    const fy = lerp(-0.55, 0.85, j / (rows - 1));   // 後排不要太後面，不然會頂出畫布              // 桶口橢圓裡的前後位置
    const halfW = rxI * Math.sqrt(1 - fy * fy) - 40;
    const n = Math.max(2, Math.round((halfW * 2) / (100 * HS)));
    for (let k = 0; k < n; k++) {
      const fx = n === 1 ? 0 : lerp(-1, 1, k / (n - 1));
      const x = cx + fx * halfW + (rnd() - 0.5) * 40;
      const d = Math.min(1, Math.hypot(fx * halfW / rxI, fy));
      const base = cyT + fy * ryI;
      heap.push({ x, y: base - 16 - 26 * (1 - d * d) + (rnd() - 0.5) * 16, key: base + (rnd() - 0.5) * 8, r: lerp(55, 72, rnd()) * HS });
    }
  }
  // 上面一層
  for (let k = 0; k < 3; k++) {
    const fx = lerp(-0.4, 0.4, k / 2) + (rnd() - 0.5) * 0.15, fy = (rnd() - 0.5) * 0.5;
    const base = cyT + fy * ryI;
    heap.push({ x: cx + fx * rxI, y: base - 36 - 10 * rnd(), key: base + 10, r: lerp(52, 62, rnd()) * HS });
  }
  for (const h of heap) {
    h.y = Math.max(h.y, h.r * 1.2 + 6);   // 紙團的尖角會超出 r 一點，整團要留在畫布裡
    // 整團留在桶口內圈裡：凸出去不像話，也會蓋住後半圈桶口的兩端，前半圈捲邊就斷在那裡、接不起來
    const lim = rxI - 24 - h.r * 1.2;
    h.x = Math.min(cx + lim, Math.max(cx - lim, h.x));
  }
  heap.sort((a, b) => a.key - b.key);
  track = [];
  for (const h of heap) paper(h.x, h.y, h.r, false);
  const heapPapers = track; track = null;
  group(heapPapers, '桶口的紙團');
}

// 4. 霧面桶身（只有前面那一面：上緣是桶口橢圓的下半圈）
const body = [...ell(cx, cyT, rxO, ryO, 0, Math.PI), ...bottomEdge()];
add(body, grad([[0, [192, 198, 206, 242]], [0.12, [224, 228, 233, 232]], [0.36, [250, 251, 252, 205]],
                [0.62, [240, 242, 245, 205]], [0.88, [212, 216, 223, 232]], [1, [188, 194, 202, 242]]], hGrad(cx - rxT, cx + rxT, cyT)));
// 縱向明暗：桶口下方被捲邊擋到一點光，底部稍暗
add(body, grad([[0, [60, 66, 78, 69]], [0.14, [60, 66, 78, 0]], [0.75, [60, 66, 78, 0]], [0.93, [60, 66, 78, 26]], [1, [60, 66, 78, 10]]], vGrad(cyT, BOTTOM, cx)));

// 桶底的亮邊：底部往內收的圓角會接到光，讓邊緣跟地上的影子分開
const base = [...bottomEdge(120, 0).reverse(), ...bottomEdge(120, 9).map(([x, y]) => [cx + (x - cx) * 0.985, y])];
blur([add(base, grad([[0, [255, 255, 255, 0]], [0.5, [255, 255, 255, 190]], [1, [255, 255, 255, 0]]], hGrad(cx - rxB, cx + rxB, cyB)))], 1.5);

// 5. 前緣捲邊（外圈下半 → 內圈下半）
// 前半圈和後半圈同一個漸層、同一組橢圓，接在一起看不出分界
const lip = [...ell(cx, cyT, rxO, ryO, 0, Math.PI), ...ell(cx, cyT, rxI, ryI, Math.PI, 0)];
add(lip, ringFill());

const path = require('/application.js').app.userDesktopPath + '\\Dew-icons-tmp\\' + (FULL ? 'trash_full' : 'trash_empty');
doc.export(path + '.png', FileExportOptions.createWithPresetName('PNG'), FileExportArea.createForWholeDocument(), { width: 512, height: 512 });
doc.saveAs(path + '.af');
console.log('uuid', doc.sessionUuid, JSON.stringify(doc.sizePixels), doc.colourProfile.name);
