//! 彈簧：照 apple-design 的兩個參數（response＝多快到位，damping＝1 不過衝、越小越彈）。
//! 固定子步長積分（舊專案踩過：掉幀時整格 dt 積分會發散）。

#[derive(Clone, Copy, Debug)]
pub struct Spring {
    pub x: f32,
    pub v: f32,
    pub target: f32,
    pub response: f32,
    pub damping: f32,
}

impl Spring {
    pub const fn new(x: f32, response: f32, damping: f32) -> Self {
        Self {
            x,
            v: 0.0,
            target: x,
            response,
            damping,
        }
    }

    pub fn step(&mut self, dt: f32) {
        let w = std::f32::consts::TAU / self.response;
        let (k, c) = (w * w, 2.0 * self.damping * w);
        let mut left = dt;
        while left > 0.0 {
            let h = left.min(1.0 / 240.0);
            self.v += (-k * (self.x - self.target) - c * self.v) * h;
            self.x += self.v * h;
            left -= h;
        }
    }

    /// `eps` 用這個值的單位（像素用 0.3、比例用 0.002）。
    pub fn at_rest(&self, eps: f32) -> bool {
        (self.x - self.target).abs() < eps && self.v.abs() < eps * 10.0
    }

    pub fn settle(&mut self) {
        self.x = self.target;
        self.v = 0.0;
    }

    /// 停下來就對齊目標，回傳還在不在動。
    pub fn run(&mut self, dt: f32, eps: f32, instant: bool) -> bool {
        if instant {
            self.settle();
            return false;
        }
        if self.at_rest(eps) {
            self.settle();
            return false;
        }
        self.step(dt);
        true
    }
}
