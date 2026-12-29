use std::sync::Arc;

use crate::{AttachmentData, SlotData};

use super::posed::Posed;
use super::{Bone, Skeleton};

/// Attachment selection, tint, sequence frame, and vertex deformation for a slot pose.
/// The resolved attachment is shared with the skin through an `Arc`.
#[derive(Debug)]
pub struct SlotPose {
    pub(crate) attachment: Option<Arc<AttachmentData>>,
    pub(crate) attachment_name: Option<Arc<str>>,
    pub(crate) attachment_skin: Option<Arc<str>>,
    pub(crate) sequence_index: i32,
    pub(crate) deform: Vec<f32>,
    pub(crate) color: [f32; 4],
    pub(crate) has_dark: bool,
    pub(crate) dark_color: [f32; 3],
}

impl Clone for SlotPose {
    fn clone(&self) -> Self {
        Self {
            attachment: self.attachment.clone(),
            attachment_name: self.attachment_name.clone(),
            attachment_skin: self.attachment_skin.clone(),
            sequence_index: self.sequence_index,
            deform: self.deform.clone(),
            color: self.color,
            has_dark: self.has_dark,
            dark_color: self.dark_color,
        }
    }
    fn clone_from(&mut self, other: &Self) {
        self.attachment = other.attachment.clone();
        self.attachment_name = other.attachment_name.clone();
        self.attachment_skin = other.attachment_skin.clone();
        self.sequence_index = other.sequence_index;
        self.deform.clone_from(&other.deform);
        self.color = other.color;
        self.has_dark = other.has_dark;
        self.dark_color = other.dark_color;
    }
}
impl SlotPose {
    pub(crate) fn from_data(data: &SlotData) -> Self {
        Self {
            attachment: None,
            attachment_name: data.attachment.clone(),
            attachment_skin: None,
            sequence_index: data.setup_pose.sequence_index,
            deform: Vec::new(),
            color: data.setup_pose.color,
            has_dark: data.setup_pose.has_dark,
            dark_color: data.setup_pose.dark_color,
        }
    }

    /// Returns the selected skin placeholder name, if any.
    pub fn attachment_name(&self) -> Option<&str> {
        self.attachment_name.as_deref()
    }

    /// Borrows the attachment resolved for this pose, if any.
    pub fn attachment(&self) -> Option<&AttachmentData> {
        self.attachment.as_deref()
    }

    /// Borrows the resolved attachment pointer, which can be cloned to retain the attachment.
    pub fn attachment_arc(&self) -> Option<&Arc<AttachmentData>> {
        self.attachment.as_ref()
    }

    /// Returns the sequence frame index. `-1` selects the attachment's setup frame.
    pub fn sequence_index(&self) -> i32 {
        self.sequence_index
    }

    /// Selects the sequence frame, or `-1` for the setup frame.
    pub fn set_sequence_index(&mut self, sequence_index: i32) {
        self.sequence_index = sequence_index;
    }

    /// Returns interleaved XY deform data. Unweighted geometry stores local positions and weighted
    /// geometry stores offsets per influence. An empty slice uses setup geometry.
    pub fn deform(&self) -> &[f32] {
        &self.deform
    }

    /// Borrows the deform buffer mutably for editing in the active attachment's vertex layout.
    pub fn deform_mut(&mut self) -> &mut Vec<f32> {
        &mut self.deform
    }

    /// Returns the light RGBA tint, including alpha.
    pub fn color(&self) -> [f32; 4] {
        self.color
    }

    /// Borrows the light RGBA tint mutably.
    pub fn color_mut(&mut self) -> &mut [f32; 4] {
        &mut self.color
    }

    /// Returns whether this pose uses the dark tint for two-color rendering.
    pub fn has_dark_color(&self) -> bool {
        self.has_dark
    }

    /// Enables or disables the dark RGB tint.
    pub fn set_has_dark_color(&mut self, has_dark: bool) {
        self.has_dark = has_dark;
    }

    /// Returns the dark RGB tint used when two-color rendering is enabled.
    pub fn dark_color(&self) -> [f32; 3] {
        self.dark_color
    }

    /// Borrows the dark RGB tint mutably.
    pub fn dark_color_mut(&mut self) -> &mut [f32; 3] {
        &mut self.dark_color
    }

    /// Assigns an attachment to this pose following upstream `SlotPose::setAttachment`:
    /// - If the same shared attachment is already set, this is a no-op and
    ///   preserves `sequence_index` and `deform`.
    /// - Clears `deform` unless both old and new attachments are vertex attachments sharing the
    ///   same `timeline_attachment_id`.
    /// - Resets `sequence_index = -1` whenever the attachment changes.
    pub(crate) fn set_attachment_resolved(
        &mut self,
        new_attachment: Option<Arc<AttachmentData>>,
        new_name: Option<Arc<str>>,
        new_skin: Option<Arc<str>>,
    ) {
        let same_attachment = match (&self.attachment, &new_attachment) {
            (None, None) => true,
            (Some(old), Some(new)) => Arc::ptr_eq(old, new),
            _ => false,
        };
        if same_attachment {
            return;
        }

        let keep_deform = match (&self.attachment, &new_attachment) {
            (Some(old), Some(new)) => {
                old.vertex_attachment_id().is_some()
                    && new.vertex_attachment_id().is_some()
                    && old.timeline_attachment_id() == new.timeline_attachment_id()
            }
            _ => false,
        };

        self.attachment = new_attachment;
        self.attachment_name = new_name;
        self.attachment_skin = new_skin;
        if !keep_deform {
            self.deform.clear();
        }
        self.sequence_index = -1;
    }
}

/// Runtime slot holding an attachment and appearance on a bone.
#[derive(Clone, Debug)]
pub struct Slot {
    pub(crate) data_index: usize,
    pub(crate) bone: usize,
    pub(crate) attachment_state: i32,
    pub(crate) pose: Posed<SlotPose>,
}

impl Slot {
    pub(crate) fn from_data(data_index: usize, data: &SlotData) -> Self {
        Self {
            data_index,
            bone: data.bone,
            attachment_state: 0,
            pose: Posed::new(SlotPose::from_data(data)),
        }
    }

    /// Returns the slot's index in [`crate::SkeletonData::slots`].
    pub fn data_index(&self) -> usize {
        self.data_index
    }

    /// Returns the index of the bone that drives the slot.
    pub fn bone_index(&self) -> usize {
        self.bone
    }

    /// Borrows the driving bone from the supplied skeleton.
    ///
    /// # Panics
    ///
    /// Panics if `skeleton` has no bone at the slot's bone index.
    pub fn bone<'a>(&self, skeleton: &'a Skeleton) -> &'a Bone {
        &skeleton.bones[self.bone]
    }

    /// Borrows the setup slot from the supplied skeleton.
    ///
    /// # Panics
    ///
    /// Panics if `skeleton` has no setup slot at this slot's data index.
    pub fn data<'a>(&self, skeleton: &'a Skeleton) -> &'a SlotData {
        &skeleton.data.slots[self.data_index]
    }

    /// Borrows the raw slot pose that animation tracks modify.
    pub fn pose(&self) -> &SlotPose {
        self.pose.raw()
    }

    /// Borrows the raw slot pose mutably.
    pub fn pose_mut(&mut self) -> &mut SlotPose {
        self.pose.raw_mut()
    }

    /// Borrows the slot pose used by rendering and bounds queries. Aliases [`Self::pose`] when
    /// unconstrained.
    pub fn applied(&self) -> &SlotPose {
        self.pose.applied()
    }

    /// Borrows the applied slot pose mutably. Edits the raw pose when unconstrained.
    pub fn applied_mut(&mut self) -> &mut SlotPose {
        self.pose.applied_mut()
    }

    #[inline]
    pub(crate) fn pose_for(&self, applied_pose: bool) -> &SlotPose {
        self.pose.get(applied_pose)
    }

    #[inline]
    pub(crate) fn pose_mut_for(&mut self, applied_pose: bool) -> &mut SlotPose {
        self.pose.get_mut(applied_pose)
    }

    pub(crate) fn set_pose_constrained(&mut self, constrained: bool) {
        self.pose.set_constrained(constrained);
    }

    pub(crate) fn reset_constrained_pose(&mut self) {
        self.pose.reset_constrained();
    }

    // Ergonomic shortcuts
    /// Returns the raw pose's attachment placeholder, if any.
    pub fn attachment_name(&self) -> Option<&str> {
        self.pose.raw().attachment_name()
    }

    /// Returns the applied pose's attachment placeholder, if any.
    pub fn applied_attachment_name(&self) -> Option<&str> {
        self.pose.applied().attachment_name()
    }

    /// Borrows the resolved attachment in the raw pose.
    pub fn attachment(&self) -> Option<&AttachmentData> {
        self.pose.raw().attachment()
    }

    /// Borrows the resolved attachment used for rendering and bounds queries.
    pub fn applied_attachment(&self) -> Option<&AttachmentData> {
        self.pose.applied().attachment()
    }

    /// Returns the raw sequence frame index. `-1` selects the setup frame.
    pub fn sequence_index(&self) -> i32 {
        self.pose.raw().sequence_index
    }

    /// Sets the raw sequence frame index. Use `-1` for the setup frame.
    pub fn set_sequence_index(&mut self, sequence_index: i32) {
        self.pose.raw_mut().sequence_index = sequence_index;
    }

    /// Returns the applied sequence frame index used for atlas lookup.
    pub fn applied_sequence_index(&self) -> i32 {
        self.pose.applied().sequence_index
    }

    /// Returns the raw pose's deform slice in the format described by [`SlotPose::deform`].
    pub fn deform(&self) -> &[f32] {
        &self.pose.raw().deform
    }

    /// Borrows the raw pose's deform buffer mutably.
    pub fn deform_mut(&mut self) -> &mut Vec<f32> {
        &mut self.pose.raw_mut().deform
    }

    /// Returns the applied deform slice used to compute world vertices.
    pub fn applied_deform(&self) -> &[f32] {
        &self.pose.applied().deform
    }

    /// Returns the raw light RGBA tint.
    pub fn color(&self) -> [f32; 4] {
        self.pose.raw().color
    }

    /// Borrows the raw light RGBA tint mutably.
    pub fn color_mut(&mut self) -> &mut [f32; 4] {
        &mut self.pose.raw_mut().color
    }

    /// Returns the applied light RGBA tint used by rendering.
    pub fn applied_color(&self) -> [f32; 4] {
        self.pose.applied().color
    }

    /// Returns whether the raw pose has the dark tint enabled.
    pub fn has_dark_color(&self) -> bool {
        self.pose.raw().has_dark
    }

    /// Enables or disables the dark tint in the raw pose.
    pub fn set_has_dark_color(&mut self, has_dark: bool) {
        self.pose.raw_mut().has_dark = has_dark;
    }

    /// Returns whether the applied pose uses the dark tint.
    pub fn applied_has_dark_color(&self) -> bool {
        self.pose.applied().has_dark
    }

    /// Returns the raw dark RGB tint.
    pub fn dark_color(&self) -> [f32; 3] {
        self.pose.raw().dark_color
    }

    /// Borrows the raw dark RGB tint mutably.
    pub fn dark_color_mut(&mut self) -> &mut [f32; 3] {
        &mut self.pose.raw_mut().dark_color
    }

    /// Returns the applied dark RGB tint used by rendering.
    pub fn applied_dark_color(&self) -> [f32; 3] {
        self.pose.applied().dark_color
    }
}
