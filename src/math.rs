//! Small vector / matrix helpers (no external deps).
use std::ops::{Add, Div, Mul, Neg, Sub};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct V3 {
    pub x: f64,
    pub y: f64,
    pub z: f64,
}

pub const fn v3(x: f64, y: f64, z: f64) -> V3 {
    V3 { x, y, z }
}

impl V3 {
    pub const ZERO: V3 = v3(0.0, 0.0, 0.0);
    pub fn dot(self, o: V3) -> f64 {
        self.x * o.x + self.y * o.y + self.z * o.z
    }
    pub fn cross(self, o: V3) -> V3 {
        v3(
            self.y * o.z - self.z * o.y,
            self.z * o.x - self.x * o.z,
            self.x * o.y - self.y * o.x,
        )
    }
    pub fn len(self) -> f64 {
        self.dot(self).sqrt()
    }
    pub fn norm(self) -> V3 {
        let l = self.len();
        if l < 1e-12 {
            v3(0.0, 1.0, 0.0)
        } else {
            self / l
        }
    }
    pub fn lerp(self, o: V3, t: f64) -> V3 {
        self + (o - self) * t
    }
    pub fn mul(self, o: V3) -> V3 {
        v3(self.x * o.x, self.y * o.y, self.z * o.z)
    }
    pub fn min(self, o: V3) -> V3 {
        v3(self.x.min(o.x), self.y.min(o.y), self.z.min(o.z))
    }
    pub fn max(self, o: V3) -> V3 {
        v3(self.x.max(o.x), self.y.max(o.y), self.z.max(o.z))
    }
    pub fn get(self, i: usize) -> f64 {
        match i {
            0 => self.x,
            1 => self.y,
            _ => self.z,
        }
    }
    pub fn set(&mut self, i: usize, v: f64) {
        match i {
            0 => self.x = v,
            1 => self.y = v,
            _ => self.z = v,
        }
    }
}

impl Add for V3 {
    type Output = V3;
    fn add(self, o: V3) -> V3 {
        v3(self.x + o.x, self.y + o.y, self.z + o.z)
    }
}
impl Sub for V3 {
    type Output = V3;
    fn sub(self, o: V3) -> V3 {
        v3(self.x - o.x, self.y - o.y, self.z - o.z)
    }
}
impl Mul<f64> for V3 {
    type Output = V3;
    fn mul(self, s: f64) -> V3 {
        v3(self.x * s, self.y * s, self.z * s)
    }
}
impl Div<f64> for V3 {
    type Output = V3;
    fn div(self, s: f64) -> V3 {
        v3(self.x / s, self.y / s, self.z / s)
    }
}
impl Neg for V3 {
    type Output = V3;
    fn neg(self) -> V3 {
        v3(-self.x, -self.y, -self.z)
    }
}

/// Affine 3x4 matrix, row-major: rows r0..r2, each [a b c t].
#[derive(Clone, Copy, Debug)]
pub struct M4 {
    pub m: [[f64; 4]; 3],
}

impl M4 {
    pub fn identity() -> M4 {
        M4 { m: [[1., 0., 0., 0.], [0., 1., 0., 0.], [0., 0., 1., 0.]] }
    }
    pub fn translate(t: V3) -> M4 {
        let mut r = M4::identity();
        r.m[0][3] = t.x;
        r.m[1][3] = t.y;
        r.m[2][3] = t.z;
        r
    }
    pub fn scale(s: V3) -> M4 {
        M4 { m: [[s.x, 0., 0., 0.], [0., s.y, 0., 0.], [0., 0., s.z, 0.]] }
    }
    pub fn rot_x(deg: f64) -> M4 {
        let (s, c) = deg.to_radians().sin_cos();
        M4 { m: [[1., 0., 0., 0.], [0., c, -s, 0.], [0., s, c, 0.]] }
    }
    pub fn rot_y(deg: f64) -> M4 {
        let (s, c) = deg.to_radians().sin_cos();
        M4 { m: [[c, 0., s, 0.], [0., 1., 0., 0.], [-s, 0., c, 0.]] }
    }
    pub fn rot_z(deg: f64) -> M4 {
        let (s, c) = deg.to_radians().sin_cos();
        M4 { m: [[c, -s, 0., 0.], [s, c, 0., 0.], [0., 0., 1., 0.]] }
    }
    /// Rotation around an arbitrary unit axis.
    pub fn rot_axis(axis: V3, deg: f64) -> M4 {
        let a = axis.norm();
        let (s, c) = deg.to_radians().sin_cos();
        let t = 1.0 - c;
        M4 {
            m: [
                [t * a.x * a.x + c, t * a.x * a.y - s * a.z, t * a.x * a.z + s * a.y, 0.],
                [t * a.x * a.y + s * a.z, t * a.y * a.y + c, t * a.y * a.z - s * a.x, 0.],
                [t * a.x * a.z - s * a.y, t * a.y * a.z + s * a.x, t * a.z * a.z + c, 0.],
            ],
        }
    }
    /// self * o  (apply o first, then self)
    pub fn then(self, o: M4) -> M4 {
        // returns o * self : apply self first, then o
        o.mul(self)
    }
    pub fn mul(self, o: M4) -> M4 {
        let a = &self.m;
        let b = &o.m;
        let mut r = [[0.0; 4]; 3];
        for i in 0..3 {
            for j in 0..4 {
                let mut s = 0.0;
                for k in 0..3 {
                    s += a[i][k] * b[k][j];
                }
                if j == 3 {
                    s += a[i][3];
                }
                r[i][j] = s;
            }
        }
        M4 { m: r }
    }
    pub fn point(&self, p: V3) -> V3 {
        let m = &self.m;
        v3(
            m[0][0] * p.x + m[0][1] * p.y + m[0][2] * p.z + m[0][3],
            m[1][0] * p.x + m[1][1] * p.y + m[1][2] * p.z + m[1][3],
            m[2][0] * p.x + m[2][1] * p.y + m[2][2] * p.z + m[2][3],
        )
    }
    pub fn vector(&self, p: V3) -> V3 {
        let m = &self.m;
        v3(
            m[0][0] * p.x + m[0][1] * p.y + m[0][2] * p.z,
            m[1][0] * p.x + m[1][1] * p.y + m[1][2] * p.z,
            m[2][0] * p.x + m[2][1] * p.y + m[2][2] * p.z,
        )
    }
    pub fn det3(&self) -> f64 {
        let m = &self.m;
        m[0][0] * (m[1][1] * m[2][2] - m[1][2] * m[2][1])
            - m[0][1] * (m[1][0] * m[2][2] - m[1][2] * m[2][0])
            + m[0][2] * (m[1][0] * m[2][1] - m[1][1] * m[2][0])
    }
    /// Transform for normals: inverse-transpose of the 3x3 part.
    pub fn normal(&self, n: V3) -> V3 {
        let m = &self.m;
        // cofactor matrix == det * inverse-transpose
        let c = [
            [
                m[1][1] * m[2][2] - m[1][2] * m[2][1],
                m[1][2] * m[2][0] - m[1][0] * m[2][2],
                m[1][0] * m[2][1] - m[1][1] * m[2][0],
            ],
            [
                m[0][2] * m[2][1] - m[0][1] * m[2][2],
                m[0][0] * m[2][2] - m[0][2] * m[2][0],
                m[0][1] * m[2][0] - m[0][0] * m[2][1],
            ],
            [
                m[0][1] * m[1][2] - m[0][2] * m[1][1],
                m[0][2] * m[1][0] - m[0][0] * m[1][2],
                m[0][0] * m[1][1] - m[0][1] * m[1][0],
            ],
        ];
        let r = v3(
            c[0][0] * n.x + c[0][1] * n.y + c[0][2] * n.z,
            c[1][0] * n.x + c[1][1] * n.y + c[1][2] * n.z,
            c[2][0] * n.x + c[2][1] * n.y + c[2][2] * n.z,
        );
        let r = if self.det3() < 0.0 { -r } else { r };
        r.norm()
    }
}

pub fn clamp(x: f64, a: f64, b: f64) -> f64 {
    x.max(a).min(b)
}
pub fn smoothstep(a: f64, b: f64, x: f64) -> f64 {
    let t = clamp((x - a) / (b - a), 0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}
pub fn mix(a: f64, b: f64, t: f64) -> f64 {
    a + (b - a) * t
}
