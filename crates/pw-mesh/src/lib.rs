//! Layer 3: the 3D model.
//!
//! [`scene::build_scene`] turns the design into triangles (walls with door and window holes,
//! floors, ceilings, door leaves, window frames and glass). [`camera`] has the orbit and walking
//! cameras, [`collide`] keeps a walker out of walls, [`shade`] is the lighting shared with the GPU
//! view, and [`raster`] draws the model on the CPU for tests and the CLI.

pub mod camera;
pub mod collide;
pub mod gltf;
pub mod raster;
pub mod scene;
pub mod shade;
pub mod trace;

pub use camera::{Camera, Orbit, Walker};
pub use collide::Obstacles;
pub use raster::{Image, ShadowMap, render};
pub use scene::{CeilingLight, Material, Mesh, Scene, SceneOptions, build_scene, ceiling_lights};
pub use trace::{Progressive, TraceSettings, Tracer, photo};

#[cfg(test)]
mod tests;
