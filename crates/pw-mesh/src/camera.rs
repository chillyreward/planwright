//! Cameras for looking at the model: orbiting around it, or walking through it at eye height.
//!
//! Angles use the plan's convention so the two views agree: a yaw of 0 looks along plan +x
//! (screen right) and a yaw of 90° looks along plan +y (screen down). Pitch is up from level.

use glam::{Mat4, Vec3, Vec4};

/// Where a camera is and what it looks at, ready to make a view-projection matrix.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Camera {
    pub eye: Vec3,
    pub target: Vec3,
    /// Vertical field of view in degrees.
    pub fov_deg: f32,
    pub near: f32,
    pub far: f32,
}

impl Camera {
    /// World → clip space for an image `aspect` (width / height) wide. Depth runs 0 (near) to 1
    /// (far), as wgpu expects.
    pub fn view_proj(&self, aspect: f32) -> Mat4 {
        perspective(self.fov_deg.to_radians(), aspect.max(1e-3), self.near, self.far)
            * look_at(self.eye, self.target, Vec3::Y)
    }

    /// Unit vector the camera looks along.
    pub fn forward(&self) -> Vec3 {
        (self.target - self.eye).normalize_or(Vec3::X)
    }
}

/// Right-handed view matrix: the camera looks down its −Z with +Y up and +X to the right.
pub fn look_at(eye: Vec3, target: Vec3, up: Vec3) -> Mat4 {
    let f = (target - eye).normalize_or(Vec3::NEG_Z);
    let r = f.cross(up).normalize_or(Vec3::X);
    let u = r.cross(f);
    Mat4::from_cols(
        Vec4::new(r.x, u.x, -f.x, 0.0),
        Vec4::new(r.y, u.y, -f.y, 0.0),
        Vec4::new(r.z, u.z, -f.z, 0.0),
        Vec4::new(-r.dot(eye), -u.dot(eye), f.dot(eye), 1.0),
    )
}

/// Right-handed perspective projection with depth 0 at `near` and 1 at `far` (wgpu's clip space).
pub fn perspective(fov_y: f32, aspect: f32, near: f32, far: f32) -> Mat4 {
    let h = 1.0 / (fov_y / 2.0).tan();
    let w = h / aspect;
    let r = far / (near - far);
    Mat4::from_cols(
        Vec4::new(w, 0.0, 0.0, 0.0),
        Vec4::new(0.0, h, 0.0, 0.0),
        Vec4::new(0.0, 0.0, r, -1.0),
        Vec4::new(0.0, 0.0, r * near, 0.0),
    )
}

/// Right-handed orthographic projection with depth 0 at `near` and 1 at `far` (wgpu's clip space),
/// for the sun's shadow map.
pub fn orthographic(left: f32, right: f32, bottom: f32, top: f32, near: f32, far: f32) -> Mat4 {
    let (rl, tb, fnr) = (right - left, top - bottom, far - near);
    Mat4::from_cols(
        Vec4::new(2.0 / rl, 0.0, 0.0, 0.0),
        Vec4::new(0.0, 2.0 / tb, 0.0, 0.0),
        Vec4::new(0.0, 0.0, -1.0 / fnr, 0.0),
        Vec4::new(-(right + left) / rl, -(top + bottom) / tb, -near / fnr, 1.0),
    )
}

/// Unit look direction for a yaw and pitch in radians.
pub fn look_dir(yaw: f32, pitch: f32) -> Vec3 {
    Vec3::new(pitch.cos() * yaw.cos(), pitch.sin(), pitch.cos() * yaw.sin())
}

/// Pitch limit: never quite straight up or down, where "up" stops meaning anything.
const PITCH_LIMIT: f32 = 89.0 * std::f32::consts::PI / 180.0;

/// Circles around a point: drag to turn, scroll to move closer.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Orbit {
    pub target: Vec3,
    pub yaw: f32,
    /// Negative looks down onto the model.
    pub pitch: f32,
    pub distance: f32,
}

impl Default for Orbit {
    fn default() -> Self {
        Self {
            target: Vec3::new(5.0, 1.0, 4.0),
            yaw: 60f32.to_radians(),
            pitch: -35f32.to_radians(),
            distance: 18.0,
        }
    }
}

impl Orbit {
    pub const FOV_DEG: f32 = 40.0;

    /// Frames a box so all of it is in view from the current direction, in an image `aspect`
    /// (width / height) wide: a narrow view needs to stand further back.
    pub fn frame(&mut self, min: Vec3, max: Vec3, aspect: f32) {
        self.target = (min + max) / 2.0;
        let radius = ((max - min).length() / 2.0).max(1.0);
        let half_v = (Self::FOV_DEG / 2.0).to_radians();
        let half_h = (half_v.tan() * aspect.max(0.1)).atan();
        self.distance = radius / half_v.min(half_h).sin() * 1.05;
    }

    pub fn rotate(&mut self, d_yaw: f32, d_pitch: f32) {
        self.yaw = (self.yaw + d_yaw).rem_euclid(std::f32::consts::TAU);
        self.pitch = (self.pitch + d_pitch).clamp(-PITCH_LIMIT, PITCH_LIMIT);
    }

    /// Moves closer (factor < 1) or further away, within sensible limits.
    pub fn zoom(&mut self, factor: f32) {
        self.distance = (self.distance * factor).clamp(0.5, 500.0);
    }

    /// Slides the target sideways and up/down in the view plane, by a distance in metres.
    pub fn pan(&mut self, right: f32, up: f32) {
        let fwd = look_dir(self.yaw, self.pitch);
        let r = fwd.cross(Vec3::Y).normalize_or(Vec3::X);
        let u = r.cross(fwd);
        self.target += r * right + u * up;
    }

    pub fn camera(&self) -> Camera {
        let fwd = look_dir(self.yaw, self.pitch);
        Camera {
            eye: self.target - fwd * self.distance,
            target: self.target,
            fov_deg: Self::FOV_DEG,
            near: (self.distance / 200.0).max(0.02),
            far: self.distance * 4.0 + 100.0,
        }
    }
}

/// A person standing in the plan: position in plan millimetres, eyes at `eye_height` mm.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Walker {
    pub x: f64,
    pub y: f64,
    pub yaw: f32,
    pub pitch: f32,
    pub eye_height: f64,
}

impl Walker {
    pub const FOV_DEG: f32 = 70.0;
    /// Shoulder radius used for bumping into walls, in mm.
    pub const RADIUS: f64 = 250.0;

    pub fn new(x: f64, y: f64, yaw: f32) -> Self {
        Self {
            x,
            y,
            yaw,
            pitch: 0.0,
            eye_height: 1600.0,
        }
    }

    pub fn look(&mut self, d_yaw: f32, d_pitch: f32) {
        self.yaw = (self.yaw + d_yaw).rem_euclid(std::f32::consts::TAU);
        self.pitch = (self.pitch + d_pitch).clamp(-PITCH_LIMIT, PITCH_LIMIT);
    }

    /// The plan direction the walker faces (unit, plan axes).
    pub fn facing(&self) -> pw_geom::Vec2 {
        pw_geom::Vec2::new(self.yaw.cos() as f64, self.yaw.sin() as f64)
    }

    pub fn camera(&self) -> Camera {
        let eye = Vec3::new(
            (self.x / 1000.0) as f32,
            (self.eye_height / 1000.0) as f32,
            (self.y / 1000.0) as f32,
        );
        Camera {
            eye,
            target: eye + look_dir(self.yaw, self.pitch),
            fov_deg: Self::FOV_DEG,
            near: 0.05,
            far: 200.0,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn depth_is_zero_at_near_and_one_at_far() {
        let p = perspective(1.0, 1.5, 0.1, 50.0);
        let z = |d: f32| {
            let c = p * Vec4::new(0.0, 0.0, -d, 1.0);
            c.z / c.w
        };
        assert!(z(0.1).abs() < 1e-5 && (z(50.0) - 1.0).abs() < 1e-5);
    }

    fn to_ndc(m: Mat4, p: Vec3) -> Vec3 {
        let c = m * Vec4::new(p.x, p.y, p.z, 1.0);
        c.truncate() / c.w
    }

    #[test]
    fn looking_down_at_the_plan_keeps_plan_right_on_the_right_and_plan_down_at_the_bottom() {
        // Yaw −90° looks toward plan "up" (−y); pitch nearly straight down.
        let o = Orbit {
            target: Vec3::new(0.0, 0.0, 0.0),
            yaw: (-90f32).to_radians(),
            pitch: (-89f32).to_radians(),
            distance: 10.0,
        };
        let m = o.camera().view_proj(1.0);
        let right = to_ndc(m, Vec3::new(1.0, 0.0, 0.0));
        let down = to_ndc(m, Vec3::new(0.0, 0.0, 1.0));
        assert!(right.x > 0.05 && right.y.abs() < 0.02, "{right:?}");
        // NDC y points up, so plan +y (down the screen) must come out negative.
        assert!(down.y < -0.05 && down.x.abs() < 0.02, "{down:?}");
    }

    #[test]
    fn a_walker_at_yaw_zero_looks_along_plan_x() {
        let wk = Walker::new(1000.0, 2000.0, 0.0);
        let c = wk.camera();
        assert!((c.forward() - Vec3::X).length() < 1e-6);
        assert!((c.eye - Vec3::new(1.0, 1.6, 2.0)).length() < 1e-6);
    }

    #[test]
    fn framing_puts_every_corner_of_the_box_on_screen() {
        let (lo, hi) = (Vec3::new(0.0, 0.0, 0.0), Vec3::new(12.0, 2.7, 8.0));
        for aspect in [16.0 / 10.0, 0.6] {
            let mut o = Orbit::default();
            o.frame(lo, hi, aspect);
            let m = o.camera().view_proj(aspect);
            for x in [lo.x, hi.x] {
                for y in [lo.y, hi.y] {
                    for z in [lo.z, hi.z] {
                        let p = to_ndc(m, Vec3::new(x, y, z));
                        assert!(
                            p.x.abs() <= 1.0 && p.y.abs() <= 1.0 && (0.0..=1.0).contains(&p.z),
                            "{aspect} {p:?}"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn pitch_never_reaches_straight_up_or_down() {
        let mut o = Orbit::default();
        o.rotate(0.0, -10.0);
        assert!(o.pitch > -std::f32::consts::FRAC_PI_2);
        o.rotate(0.0, 20.0);
        assert!(o.pitch < std::f32::consts::FRAC_PI_2);
    }
}
