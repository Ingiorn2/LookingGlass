//! Skinning of opaque model surfaces on the graphics chip (handheld).
//!
//! The CPU path poses every vertex of every model each frame, works out
//! normals and lighting, copies the mesh once per material layer and uploads
//! it all again (1.3-1.9 MB a frame on the handheld). Here each surface's
//! weights, texture coordinates and a normal go to the graphics chip once;
//! a frame sends only a table of bone rotations and positions, and the vertex
//! shader poses, lights and maps the surface. Transparent surfaces (they are
//! sorted by triangle on the CPU), layers whose mapping or opacity depends on
//! the view (environment maps, vector mapping, view-angle opacity, turbulence)
//! and bone-scaled or faded models keep the CPU path.
//! LOOKING_GLASS_GPU_SKIN=0 turns the GPU path off.
use crate::skeletal::{Surface, Transform};
use macroquad::miniquad::{BufferId, BufferSource, BufferType, BufferUsage, UniformDesc, UniformType};
use macroquad::prelude::*;
use std::{cell::RefCell, collections::HashMap, rc::Rc};

/// Bones one surface may use (two vec4 each). With the other vertex uniforms
/// this stays within the 128 vectors every GLES2 device offers.
pub const MAX_BONES: usize = 56;
pub const MAX_WEIGHTS: usize = 4;

pub fn enabled() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var("LOOKING_GLASS_GPU_SKIN").map_or(true, |v| v.trim() != "0"))
        && !crate::frame_profile::diag("cpu_skin")
}

pub const VERTEX: &str = r#"#version 100
attribute vec2 texcoord; attribute vec4 skinBones;
attribute vec4 skinW0; attribute vec4 skinW1; attribute vec4 skinW2; attribute vec4 skinW3;
attribute vec4 skinNormal;
uniform mat4 Model; uniform mat4 Projection;
uniform vec4 SkinPalette[112];
uniform vec4 SkinOrigin; uniform vec4 SkinUv0; uniform vec4 SkinUv1; uniform vec4 SkinColor;
varying highp vec2 uv; varying highp vec3 lm; varying lowp vec4 color; varying highp vec3 worldPosition;
vec3 qrot(vec4 q, vec3 v){return v+2.0*cross(q.xyz,cross(q.xyz,v)+q.w*v);}
vec3 bonePoint(float bone, vec4 w){int b=int(bone+0.5)*2;return w.w*(qrot(SkinPalette[b],w.xyz*SkinOrigin.w)+SkinPalette[b+1].xyz);}
void main(){
 vec3 p=bonePoint(skinBones.x,skinW0)+bonePoint(skinBones.y,skinW1)+bonePoint(skinBones.z,skinW2)+bonePoint(skinBones.w,skinW3)+SkinOrigin.xyz;
 worldPosition=(Model*vec4(p,1.0)).xyz; gl_Position=Projection*vec4(worldPosition,1.0);
 vec3 n=normalize(qrot(SkinPalette[int(skinBones.x+0.5)*2],skinNormal.xyz)+vec3(0.0,0.0,1e-6));
 float light=mix(0.65+0.35*max(dot(n,vec3(0.25916,-0.43193,0.86387)),0.0),1.0,SkinColor.x);
 uv=vec2(dot(SkinUv0.xy,texcoord)+SkinUv1.x,dot(SkinUv0.zw,texcoord)+SkinUv1.y);
 lm=vec3(0.0); color=vec4(vec3(light),SkinColor.w);
}
"#;

pub fn uniforms() -> Vec<UniformDesc> {
    vec![
        UniformDesc::new("SkinPalette", UniformType::Float4).array(MAX_BONES * 2),
        UniformDesc::new("SkinOrigin", UniformType::Float4),
        UniformDesc::new("SkinUv0", UniformType::Float4),
        UniformDesc::new("SkinUv1", UniformType::Float4),
        UniformDesc::new("SkinColor", UniformType::Float4),
    ]
}

/// One surface's geometry on the graphics chip.
pub struct Buffers {
    pub vertex: BufferId,
    pub index: BufferId,
    pub count: usize,
    /// Skeleton bone of each palette slot.
    pub bones: Vec<usize>,
}
impl Drop for Buffers {
    fn drop(&mut self) {
        let mut gl = unsafe { get_internal_gl() };
        // Queued draws may still read these buffers.
        gl.flush();
        gl.quad_context.delete_buffer(self.vertex);
        gl.quad_context.delete_buffer(self.index);
    }
}

thread_local! {
    /// Per surface (by address and size): its buffers, or None when it can't
    /// be skinned here (too many bones or weights).
    static CACHE: RefCell<HashMap<(usize, usize, usize), Option<Rc<Buffers>>>> = RefCell::default();
}
/// Forget all surfaces (a level's models are about to be freed).
pub fn clear() {
    CACHE.with(|c| c.borrow_mut().clear());
}

#[repr(C)]
#[derive(Clone, Copy)]
struct SkinVertex {
    uv: [f32; 2],
    bones: [f32; 4],
    weights: [[f32; 4]; 4],
    normal: [f32; 4],
}

/// The buffers of `surface`, built on first use from the pose it is first
/// drawn in (the normals are taken from that pose, then follow each
/// vertex's main bone).
pub fn buffers(surface: &Surface, pose: &[Transform]) -> Option<Rc<Buffers>> {
    let key = (surface as *const Surface as usize, surface.vertices.len(), surface.indices.len());
    if let Some(found) = CACHE.with(|c| c.borrow().get(&key).cloned()) {
        return found;
    }
    let built = build(surface, pose).map(Rc::new);
    if built.is_none() {
        crate::frame_profile::count("n_gpu_skin_rejected", 1);
    }
    CACHE.with(|c| c.borrow_mut().insert(key, built.clone()));
    built
}

fn build(surface: &Surface, pose: &[Transform]) -> Option<Buffers> {
    if surface.vertices.is_empty()
        || surface.indices.is_empty()
        || surface.vertices.len() >= u16::MAX as usize
        || surface.vertices.iter().any(|v| v.weights.is_empty() || v.weights.len() > MAX_WEIGHTS)
    {
        return None;
    }
    let mut bones: Vec<usize> = Vec::new();
    let mut slot = HashMap::new();
    for v in &surface.vertices {
        for w in &v.weights {
            if w.bone >= pose.len() {
                return None;
            }
            slot.entry(w.bone).or_insert_with(|| {
                bones.push(w.bone);
                bones.len() - 1
            });
        }
    }
    if bones.len() > MAX_BONES {
        return None;
    }
    // Smooth normals of the first pose, as the CPU path makes them.
    let positions: Vec<Vec3> = surface.vertices.iter().map(|v| v.position(pose)).collect();
    let mut normals = vec![Vec3::ZERO; positions.len()];
    for tri in surface.indices.chunks_exact(3) {
        let [a, b, c] = [tri[0] as usize, tri[1] as usize, tri[2] as usize];
        if a.max(b).max(c) >= positions.len() {
            return None;
        }
        let n = (positions[b] - positions[a]).cross(positions[c] - positions[a]);
        for i in [a, b, c] {
            normals[i] += n;
        }
    }
    let vertices: Vec<SkinVertex> = surface
        .vertices
        .iter()
        .zip(&normals)
        .map(|(v, n)| {
            let main = v
                .weights
                .iter()
                .max_by(|a, b| a.amount.total_cmp(&b.amount))
                .unwrap();
            let mut out = SkinVertex {
                uv: [v.uv.x, v.uv.y],
                bones: [slot[&main.bone] as f32; 4],
                weights: [[0.; 4]; 4],
                normal: [0.; 4],
            };
            // The main bone first: its rotation also turns the normal.
            let mut order: Vec<_> = v.weights.iter().collect();
            order.sort_by(|a, b| b.amount.total_cmp(&a.amount));
            for (k, w) in order.into_iter().enumerate() {
                out.bones[k] = slot[&w.bone] as f32;
                out.weights[k] = [w.offset.x, w.offset.y, w.offset.z, w.amount];
            }
            let local = pose[main.bone].rotation.inverse() * n.normalize_or_zero();
            out.normal = [local.x, local.y, local.z, 0.];
            out
        })
        .collect();
    let gl = unsafe { get_internal_gl() };
    let vertex = gl.quad_context.new_buffer(
        BufferType::VertexBuffer,
        BufferUsage::Immutable,
        BufferSource::slice(&vertices),
    );
    let index = gl.quad_context.new_buffer(
        BufferType::IndexBuffer,
        BufferUsage::Immutable,
        BufferSource::slice(&surface.indices),
    );
    Some(Buffers { vertex, index, count: surface.indices.len(), bones })
}

/// The palette for one draw: per slot the rotation and the position of the
/// bone with the model's placement and scale applied; `origin` (xyz, scale
/// in w) completes it in the shader.
pub fn palette(buffers: &Buffers, pose: &[Transform], transform: Transform, scale: f32) -> (Vec<Vec4>, Vec4) {
    let mut out = vec![Vec4::ZERO; MAX_BONES * 2];
    for (i, &bone) in buffers.bones.iter().enumerate() {
        let b = pose[bone];
        let q = (transform.rotation * b.rotation).normalize();
        out[i * 2] = Vec4::from(q);
        out[i * 2 + 1] = (transform.rotation * (b.translation * scale)).extend(0.);
    }
    (out, transform.translation.extend(scale))
}
