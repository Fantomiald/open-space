pub struct Grid {
    pub width: i32,
    pub height: i32,
    pub data: Vec<u8>,
}

pub fn round(value: f64) -> f64 {
    (value + 0.5).floor()
}

pub fn wrap(value: f64, size: f64) -> f64 {
    ((value % size) + size) % size
}

pub fn mix(from: u32, to: u32, share: f64) -> u32 {
    let part = |shift: u32| {
        let (start, end) = (f64::from((from >> shift) & 255), f64::from((to >> shift) & 255));
        (round(start + (end - start) * share) as u32) << shift
    };
    part(16) | part(8) | part(0)
}

pub fn hash(value: i32) -> f64 {
    let mixed = value.wrapping_mul(374_761_393).wrapping_add(668_265_263);
    let mixed = (mixed ^ ((mixed as u32) >> 13) as i32).wrapping_mul(1_274_126_177);
    f64::from((mixed ^ ((mixed as u32) >> 16) as i32) as u32) / 4_294_967_296.0
}

pub struct Dice(u32);

impl Dice {
    pub fn new(seed: u32) -> Self {
        Self(seed)
    }

    pub fn next(&mut self) -> f64 {
        self.0 = self.0.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        f64::from(self.0) / 4_294_967_296.0
    }

    pub fn span(&mut self, low: f64, high: f64) -> f64 {
        low + self.next() * (high - low)
    }

    pub fn pick<T: Copy>(&mut self, list: &[T]) -> T {
        list[(self.next() * list.len() as f64) as usize]
    }
}

impl Grid {
    pub fn new(height: i32) -> Self {
        Self { width: 0, height, data: vec![] }
    }

    pub fn resize(&mut self, width: i32) {
        self.width = width;
        self.data = vec![0; (width * self.height * 4) as usize];
    }

    pub fn clear(&mut self) {
        self.data.fill(0);
    }

    pub fn fill(&mut self, left: impl Into<f64>, top: impl Into<f64>, width: impl Into<f64>, height: impl Into<f64>, color: u32) {
        self.blend(left, top, width, height, color, 1.0);
    }

    pub fn blend(&mut self, left: impl Into<f64>, top: impl Into<f64>, width: impl Into<f64>, height: impl Into<f64>, color: u32, alpha: f64) {
        let (x, y) = (round(left.into()) as i32, round(top.into()) as i32);
        let right = self.width.min(x + width.into() as i32).max(0);
        let bottom = self.height.min(y + height.into() as i32);
        let [_, red, green, blue] = color.to_be_bytes();
        let from = x.max(0);
        if from >= right {
            return;
        }
        for row in y.max(0)..bottom {
            let line = &mut self.data[((row * self.width + from) * 4) as usize..((row * self.width + right) * 4) as usize];
            for pixel in line.as_chunks_mut::<4>().0 {
                if alpha >= 1.0 {
                    *pixel = [red, green, blue, 255];
                } else if pixel[3] != 0 {
                    for (channel, wanted) in pixel.iter_mut().zip([red, green, blue]) {
                        let now = f64::from(*channel);
                        *channel = round(now + (f64::from(wanted) - now) * alpha) as u8;
                    }
                }
            }
        }
    }

    pub fn wash(&mut self, color: u32, alpha: f64) {
        if alpha > 0.0 {
            self.blend(0, 0, self.width, self.height, color, alpha.min(0.999));
        }
    }

    pub fn lay(&mut self, over: &Self) {
        for (pixel, laid) in self.data.as_chunks_mut::<4>().0.iter_mut().zip(over.data.as_chunks::<4>().0) {
            if laid[3] != 0 {
                *pixel = *laid;
            }
        }
    }

    pub fn stamp(&mut self, rows: &[impl AsRef<str>], left: f64, top: f64, color: u32) {
        for (dy, row) in rows.iter().enumerate() {
            for (dx, _) in row.as_ref().bytes().enumerate().filter(|(_, letter)| *letter == b'#') {
                self.fill(round(left) + dx as f64, round(top) + dy as f64, 1, 1, color);
            }
        }
    }
}
