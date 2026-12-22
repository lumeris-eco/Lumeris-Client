//! Bone matrices of a model, `0x52f5a0`. The client keeps row vectors, so its products read the other way round here.

use eco_assets::anim::{Clip, Transform};
use eco_assets::mrb::{Mesh, Skeleton};
use glam::{Mat4, Quat, Vec3};

fn matrix(t: Transform) -> Mat4 {
    Mat4::from_scale_rotation_translation(
        Vec3::from(t.scale),
        Quat::from_array(t.rotation),
        Vec3::from(t.position),
    )
}

/// What is in the file: a bone's bind pose in model space, or a socket relative to its parent.
fn stored(skeleton: &Skeleton, bone: usize) -> Mat4 {
    let b = &skeleton.bones[bone];
    matrix(Transform {
        position: b.position,
        rotation: b.rotation,
        scale: b.scale,
    })
}

/// A socket can have the same name as a bone (monster 1488), and is never meant here.
fn bone(skeleton: &Skeleton, name: &[u8]) -> Option<usize> {
    let mut bones = skeleton.bones.iter();
    bones.position(|b| !b.socket && b.name == name)
}

pub struct Pose {
    root: Mat4,
    /// Bone to world. None: nothing moves the model and it keeps its bind pose.
    bones: Option<Vec<Mat4>>,
}

impl Pose {
    /// `clip` with its time in milliseconds. A bone the clip does not name stays at its parent, not in its bind pose.
    pub fn new(skeleton: &Skeleton, clip: Option<(&Clip, f32)>, root: Mat4) -> Self {
        let bones = clip.map(|(clip, time)| {
            let mut local = vec![Mat4::IDENTITY; skeleton.bones.len()];
            for (track, name) in clip.bones.iter().enumerate() {
                if let Some(i) = bone(skeleton, name) {
                    local[i] = matrix(clip.sample(track, time));
                }
            }
            let mut world: Vec<Mat4> = Vec::with_capacity(local.len());
            for (i, (bone, local)) in skeleton.bones.iter().zip(local).enumerate() {
                // Clips do not move sockets.
                let local = if bone.socket {
                    stored(skeleton, i)
                } else {
                    local
                };
                world.push(bone.parent.map_or(root, |p| world[p]) * local);
            }
            world
        });
        Self { root, bones }
    }

    /// Where another model attaches.
    pub fn socket(&self, skeleton: &Skeleton, name: &[u8]) -> Option<Mat4> {
        let i = skeleton
            .bones
            .iter()
            .position(|b| b.socket && b.name == name)?;
        Some(match &self.bones {
            Some(bones) => bones[i],
            // Every bone is then at the root, whatever its bind pose.
            None => self.root * stored(skeleton, i),
        })
    }

    /// One matrix per `mesh.palette` entry, or a single one for a rigid mesh.
    pub fn palette(&self, skeleton: &Skeleton, mesh: &Mesh) -> Vec<Mat4> {
        let Some(bones) = self.bones.as_ref().filter(|_| !mesh.palette.is_empty()) else {
            return vec![self.root; mesh.palette.len().max(1)];
        };
        let each = mesh.palette.iter().map(|name| {
            // A name the skeleton lacks follows the first bone.
            let i = bone(skeleton, name).unwrap_or(0);
            bones
                .get(i)
                .map_or(self.root, |b| *b * stored(skeleton, i).inverse())
        });
        each.collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eco_assets::anim::parse_clip;
    use eco_assets::archive::Archive;
    use eco_assets::mrb::parse_model;
    use std::path::Path;

    fn read(archive: &str, name: &str) -> Vec<u8> {
        let mut archive = Archive::open(&Path::new("../../data").join(archive)).unwrap();
        archive.read(name.as_bytes()).unwrap().unwrap()
    }

    #[test]
    fn bone_with_the_name_of_a_socket_is_animated() {
        let model = parse_model(&read("monster/mrb", "1488_00_00_00.MRB")).unwrap();
        let clip = parse_clip(&read("monster/anim", "1488_00_111.MRB")).unwrap();
        let i = bone(&model.skeleton, b"s14").unwrap();
        assert!(model.skeleton.bones[i - 1].socket && model.skeleton.bones[i - 1].name == b"s14");
        let pose = Pose::new(&model.skeleton, Some((&clip, 0.0)), Mat4::IDENTITY);
        let bones = pose.bones.unwrap();
        let parent = model.skeleton.bones[i].parent.unwrap();
        let track = clip.bones.iter().rposition(|b| b == b"s14").unwrap();
        let expected = bones[parent] * matrix(clip.sample(track, 0.0));
        assert!(bones[i].abs_diff_eq(expected, 1e-4));
    }

    #[test]
    fn without_a_clip_everything_is_at_the_root() {
        let model = parse_model(&read("chara/mrb", "00_00_00.MRB")).unwrap();
        let root = Mat4::from_translation(Vec3::X);
        let pose = Pose::new(&model.skeleton, None, root);
        let bones = pose.palette(&model.skeleton, &model.meshes[0]);
        assert!(bones.iter().all(|b| *b == root));
        let sockets = model.skeleton.bones.iter();
        let i = sockets.clone().position(|b| b.name == b"s00").unwrap();
        let socket = pose.socket(&model.skeleton, b"s00").unwrap();
        assert_eq!(socket, root * stored(&model.skeleton, i));
    }
}
