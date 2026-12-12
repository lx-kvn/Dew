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

// ---- 幾何：上寬下窄的圓筒，底部是跟桶口同方向的橢圓弧 ----
const cx = 512, cyT = 196, rxT = 300, ryT = 64, LIP = 7;
// 桶口的環：左右寬 RIM、前後厚 RIM_Y。照透視算前後只剩 5 px，縮到圖示大小就看不到，
// 所以前後故意加厚；前後兩邊一樣厚。
const rxO = rxT + LIP, ryO = ryT + 4, RIM = 24, RIM_Y = 12;
const rxI = rxO - RIM, ryI = ryO - RIM_Y;
const ringFill = () => grad([[0, [252, 252, 253]], [0.5, [228, 231, 235]], [1, [252, 252, 253]]], vGrad(cyT - ryO, cyT + ryO, cx));   // 桶口
const cyB = 912, rxB = 224, ryB = 54;             // 桶底（約上緣 0.75 倍）
const xAt = (y, side) => cx + side * lerp(rxT, rxB, (y - cyT) / (cyB - cyT));
// 桶底的大圓角：真的桶子底部是一圈半徑 CR 的圓角。從斜上方看，底部輪廓就是
// 「縮小的底面橢圓」往外推 CR 的距離，左右兩角變成半徑約 CR 的圓弧，最低點不變。
const CR = 72;
const rxF = rxB - CR, ryF = ryB * (rxF / rxB), cyF = cyB + ryB - ryF - CR;
function bottomEdge(n = 120, lift = 0) {               // 從左到右
  const pts = [];
  for (let i = 0; i <= n; i++) {
    const t = Math.PI - (i / n) * Math.PI;
    const ex = rxF * Math.cos(t), ey = ryF * Math.sin(t);
    const nx = ryF * Math.cos(t), ny = rxF * Math.sin(t), nl = Math.hypot(nx, ny);
    pts.push([cx + ex + CR * nx / nl, cyF + ey + CR * ny / nl - lift]);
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
// 地上的影子：桶底是大圓角，影子也跟著收窄（不然圓角旁邊會空一塊），往前延伸一點。
// 兩層：大而淡的一層往前擴散，貼著桶底的一層小而深一點，讓桶子「站」在地上。
const sh = add(ell(cx, cyB + 36, rxF + CR * 1.05, ryB * 0.9), solid(20, 25, 35, 68)); blur([sh], 46);
const shC = add(ell(cx, cyB + ryB - 20, rxF + CR * 0.7, 28), solid(20, 25, 35, 40)); blur([shC], 16);
// 貼著桶底輪廓的一圈影子：只畫在桶身外面（桶身是半透明的，畫在裡面會透出一條暗帶），
// 沿著底邊和左右兩個圓角往外暈開，圓角往上收的地方旁邊也有影子，桶子才不會像浮起來
{
  const inner = bottomEdge(120);
  const up = 46;   // 圓角上方的桶身側邊也往上延伸一點，影子才不會在圓角起點突然斷掉
  const innerPath = [[xAt(cyF - up, -1), cyF - up], ...inner, [xAt(cyF - up, 1), cyF - up]];
  const outerPath = innerPath.map(([x, y]) => {
    const dx = (x - cx) / rxB, dy = Math.max(0, y - cyF) / ryB, l = Math.hypot(dx, dy) || 1;
    // 越往上越細：圓角起點以上慢慢收到 0，影子不會在側邊突然斷掉
    const t = Math.min(1, Math.max(0, (y - (cyF - up)) / (up + 40))), k = t * t * (3 - 2 * t);
    return [x + 10 * k * dx / l, y + (10 * dy / l + 6) * k];
  });
  const hug = add([...outerPath, ...innerPath.reverse()], solid(20, 25, 35, 50));
  blur([hug], 10);
}

// 2. 桶口外圈（整圈）＋ 桶口內側
// 整圈的環（後半圈露在外面；前半圈最後會再用同樣的漸層蓋一次，兩邊接起來沒有縫）
add([ell(cx, cyT, rxO, ryO), ell(cx, cyT, rxI, ryI).reverse()], ringFill());
const inside = add(ell(cx, cyT, rxI, ryI),
  grad([[0, [198, 203, 211, 242]], [0.45, [216, 219, 224, 230]], [1, [226, 230, 235, 230]]], vGrad(cyT - ryI, cyT + ryI, cx)));
// 後緣往下擋住光，在後壁上方留一條影子；半徑要大、淡一點，不然看起來很硬
innerShadow(inside, 50, 20, 0.15, globalThis.DEW_MULTIPLY);
// 後壁隔著霧面透出來的影子
const back = [...ell(cx, cyT + 40, rxI - 20, ryI - 16, 0, Math.PI), ...ell(cx, cyB - 40, rxB - 40, ryB - 14, Math.PI, 0)];
blur([add(back, solid(105, 112, 124, 80))], 30);

// 3. 滿的：桶身裡面塞滿紙（隔著霧面會模糊看到）
if (FULL) {
  // 桶身裡的紙：格子狀排滿再錯開一點，整批一起模糊（隔著霧面）
  collect = [];
  // 桶身裡的紙：在桶身範圍裡隨機撒點，彼此保持一點距離（不排格子，看起來才不會重複），
  // 大小不一、隨機前後
  const spots = [];
  for (let tries = 0; tries < 4000 && spots.length < 60; tries++) {
    const y = lerp(cyT + 70, cyF + 30, rnd());
    const l = xAt(y, -1) + 70, r = xAt(y, 1) - 70;
    const x = lerp(l, r, rnd()), rr = lerp(42, 66, rnd());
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
    const fy = lerp(-0.75, 0.85, j / (rows - 1));              // 桶口橢圓裡的前後位置
    const halfW = rxI * Math.sqrt(1 - fy * fy) - 40;
    const n = Math.max(2, Math.round((halfW * 2) / 100));
    for (let k = 0; k < n; k++) {
      const fx = n === 1 ? 0 : lerp(-1, 1, k / (n - 1));
      const x = cx + fx * halfW + (rnd() - 0.5) * 40;
      const d = Math.min(1, Math.hypot(fx * halfW / rxI, fy));
      const base = cyT + fy * ryI;
      heap.push({ x, y: base - 16 - 26 * (1 - d * d) + (rnd() - 0.5) * 16, key: base + (rnd() - 0.5) * 8, r: lerp(55, 72, rnd()) });
    }
  }
  // 上面一層
  for (let k = 0; k < 3; k++) {
    const fx = lerp(-0.4, 0.4, k / 2) + (rnd() - 0.5) * 0.15, fy = (rnd() - 0.5) * 0.5;
    const base = cyT + fy * ryI;
    heap.push({ x: cx + fx * rxI, y: base - 54 - 10 * rnd(), key: base + 10, r: lerp(52, 62, rnd()) });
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
add(body, grad([[0, [60, 66, 78, 69]], [0.14, [60, 66, 78, 0]], [0.75, [60, 66, 78, 0]], [0.93, [60, 66, 78, 26]], [1, [60, 66, 78, 10]]], vGrad(cyT, cyB + ryB, cx)));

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
