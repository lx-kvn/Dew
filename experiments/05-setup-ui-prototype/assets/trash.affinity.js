// 實驗 05 的資源回收筒圖示：在 Affinity 的「腳本」裡跑（Affinity MCP 的 execute_script）。
// 先設 globalThis.DEW_FULL = true／false 再 require 這支檔案，會新開一份 1024 px、sRGB 的文件，
// 畫完後在桌面的 Dew-icons-tmp 資料夾存成 trash_full／trash_empty 的 .png（512 px）和 .af。
// globalThis.DEW_MULTIPLY 可以給一個「色彩增值」的混合模式（從 Affinity 裡現有的效果拿），沒給就用一般混合。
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
  return node;
}
let collect = null;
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

// 一團紙：外圈 + 內圈兩層頂點交錯成三角摺面，光從左上來，摺面依朝向決定明暗
function paper(px, py, r) {
  const n = 9 + Math.floor(rnd() * 3), k = 4 + Math.floor(rnd() * 2), rot = rnd() * Math.PI * 2;
  const P = (t, rr) => [px + rr * Math.cos(t), py + rr * 0.8 * Math.sin(t)];
  const outer = [], inner = [];
  for (let i = 0; i < n; i++) outer.push({ t: rot + (i + (rnd() - 0.5) * 0.5) / n * Math.PI * 2, p: null });
  outer.forEach(o => o.p = P(o.t, r * lerp(0.78, 1.05, rnd())));
  for (let j = 0; j < k; j++) { const t = rot + (j + rnd() * 0.8) / k * Math.PI * 2; inner.push({ t, p: P(t, r * lerp(0.25, 0.6, rnd())) }); }
  const near = t => { let best = 0, bd = 9; inner.forEach((q, j) => { let d = Math.abs(Math.atan2(Math.sin(t - q.t), Math.cos(t - q.t))); if (d < bd) { bd = d; best = j; } }); return best; };
  const tris = [];
  for (let i = 0; i < n; i++) {
    const a = outer[i], b = outer[(i + 1) % n];
    const ja = near(a.t), jb = near(b.t);
    tris.push([a.p, b.p, inner[jb].p]);
    if (ja !== jb) tris.push([a.p, inner[jb].p, inner[ja].p]);
  }
  for (let j = 1; j < k - 1; j++) tris.push([inner[0].p, inner[j].p, inner[j + 1].p]);
  const tinted = rnd() < 0.35, tints = [[120, 170, 230], [240, 190, 90], [230, 120, 120], [140, 200, 150]];
  const tc = tints[Math.floor(rnd() * tints.length)];
  add(outer.map(o => o.p), solid(225, 228, 233));
  for (const tri of tris) {
    const mx = (tri[0][0] + tri[1][0] + tri[2][0]) / 3 - px, my = (tri[0][1] + tri[1][1] + tri[2][1]) / 3 - py;
    const len = Math.hypot(mx, my) || 1;
    const lit = (-(mx / len) * 0.6 - (my / len) * 0.8);          // 朝左上的面比較亮
    let v = Math.round(Math.max(170, Math.min(253, 222 + lit * 22 + (rnd() - 0.5) * 34)));
    let col = [v, v + 1, Math.min(255, v + 3)];
    if (tinted && rnd() < 0.4) col = col.map((x, i) => Math.round(lerp(x, tc[i], 0.5)));
    add(tri, solid(col[0], col[1], col[2]), RGBA8(175, 179, 187, 95), 1.1);
  }
}

// 1. 地上的影子
const sh = add(ell(cx, cyB + 22, 236, 30), solid(20, 25, 35, 110)); blur([sh], 45);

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
  // 桶身裡的紙：先全部畫完再一起群組模糊，排在桶身內側、不碰到邊
  collect = [];
  for (let y = cyT + 70; y < cyB - 30; y += 58) {
    const l = xAt(y, -1) + 105, r = xAt(y, 1) - 105;
    for (let x = l + rnd() * 30; x <= r; x += 78) {
      paper(x, y + (rnd() - 0.5) * 24, lerp(50, 64, rnd()));
    }
  }
  blur(collect, 6); collect = null;
  // 從桶口堆出來的紙，後面的先畫
  const heap = [];
  for (let i = 0; i < 24; i++) {
    const t = rnd() * Math.PI * 2, d = Math.sqrt(rnd());
    heap.push([cx + Math.cos(t) * d * (rxT - 70), cyT - 10 + Math.sin(t) * d * (ryT - 8) - (1 - d) * 40]);
  }
  heap.sort((a, b) => a[1] - b[1]);
  for (const [x, y] of heap) paper(x, y, lerp(50, 68, rnd()));
}

// 4. 霧面桶身（只有前面那一面：上緣是桶口橢圓的下半圈）
const body = [...ell(cx, cyT, rxO, ryO, 0, Math.PI), ...ell(cx, cyB, rxB, ryB, Math.PI, 0)];
add(body, grad([[0, [192, 198, 206, 242]], [0.12, [224, 228, 233, 232]], [0.36, [250, 251, 252, 205]],
                [0.62, [240, 242, 245, 205]], [0.88, [212, 216, 223, 232]], [1, [188, 194, 202, 242]]], hGrad(cx - rxT, cx + rxT, cyT)));
// 縱向明暗：桶口下方被捲邊擋到一點光，底部稍暗
add(body, grad([[0, [60, 66, 78, 69]], [0.14, [60, 66, 78, 0]], [0.75, [60, 66, 78, 0]], [0.93, [60, 66, 78, 26]], [1, [60, 66, 78, 10]]], vGrad(cyT, cyB + ryB, cx)));

// 桶底的亮邊：底部往內收的圓角會接到光，讓邊緣跟地上的影子分開
const base = [...ell(cx, cyB, rxB, ryB, 0, Math.PI), ...ell(cx, cyB - 9, rxB - 2, ryB, Math.PI, 0)];
blur([add(base, grad([[0, [255, 255, 255, 0]], [0.5, [255, 255, 255, 190]], [1, [255, 255, 255, 0]]], hGrad(cx - rxB, cx + rxB, cyB)))], 1.5);

// 5. 前緣捲邊（外圈下半 → 內圈下半）
// 前半圈和後半圈同一個漸層、同一組橢圓，接在一起看不出分界
const lip = [...ell(cx, cyT, rxO, ryO, 0, Math.PI), ...ell(cx, cyT, rxI, ryI, Math.PI, 0)];
add(lip, ringFill());

const path = require('/application.js').app.userDesktopPath + '\\Dew-icons-tmp\\' + (FULL ? 'trash_full' : 'trash_empty');
doc.export(path + '.png', FileExportOptions.createWithPresetName('PNG'), FileExportArea.createForWholeDocument(), { width: 512, height: 512 });
doc.saveAs(path + '.af');
console.log('uuid', doc.sessionUuid, JSON.stringify(doc.sizePixels), doc.colourProfile.name);
