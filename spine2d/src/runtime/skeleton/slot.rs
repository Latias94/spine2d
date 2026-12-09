use std::sync::Arc;

use crate::{AttachmentData, SlotData};

use super::posed::Posed;
use super::{Bone, Skeleton};

/// Slot pose state storing an `Option<Arc<AttachmentData>>` directly alongside its placeholder
/// name and source skin for O(1) rendering, custom runtime skin support, exact attachment identity
/// checks, and zero-allocation steady-state resets via `clone_from`.
#[derive(Clone, Debug)]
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

    pub(crate) fn copy_from_in_place(&mut self, other: &Self) {
        self.attachment = other.attachment.clone();
        self.attachment_name = other.attachment_name.clone();
        self.attachment_skin = other.attachment_skin.clone();
        self.sequence_index = other.sequence_index;
        self.deform.clone_from(&other.deform);
        self.color = other.color;
        self.has_dark = other.has_dark;
        self.dark_color = other.dark_color;
    }

    pub fn attachment_name(&self) -> Option<&str> {
        self.attachment_name.as_deref()
    }

    pub fn attachment(&self) -> Option<&AttachmentData> {
        self.attachment.as_deref()
    }

    pub fn attachment_arc(&self) -> Option<&Arc<AttachmentData>> {
        self.attachment.as_ref()
    }

    pub fn sequence_index(&self) -> i32 {
        self.sequence_index
    }

    pub fn set_sequence_index(&mut self, sequence_index: i32) {
        self.sequence_index = sequence_index;
    }

    pub fn deform(&self) -> &[f32] {
        &self.deform
    }

    pub fn deform_mut(&mut self) -> &mut Vec<f32> {
        &mut self.deform
    }

    pub fn color(&self) -> [f32; 4] {
        self.color
    }

    pub fn color_mut(&mut self) -> &mut [f32; 4] {
        &mut self.color
    }

    pub fn has_dark_color(&self) -> bool {
        self.has_dark
    }

    pub fn set_has_dark_color(&mut self, has_dark: bool) {
        self.has_dark = has_dark;
    }

    pub fn dark_color(&self) -> [f32; 3] {
        self.dark_color
    }

    pub fn dark_color_mut(&mut self) -> &mut [f32; 3] {
        &mut self.dark_color
    }

    /// Assigns an attachment to this pose following upstream `SlotPose::setAttachment`:
    /// - If the exact same attachment (`attachment_id`) is already set, this is a no-op and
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
            (Some(old), Some(new)) => {
                Arc::ptr_eq(old, new) && old.attachment_id() == new.attachment_id()
            }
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

    pub fn data_index(&self) -> usize {
        self.data_index
    }

    pub fn bone_index(&self) -> usize {
        self.bone
    }

    pub fn bone<'a>(&self, skeleton: &'a Skeleton) -> &'a Bone {
        &skeleton.bones[self.bone]
    }

    pub fn data<'a>(&self, skeleton: &'a Skeleton) -> &'a SlotData {
        &skeleton.data.slots[self.data_index]
    }

    pub fn pose(&self) -> &SlotPose {
        self.pose.raw()
    }

    pub fn pose_mut(&mut self) -> &mut SlotPose {
        self.pose.raw_mut()
    }

    pub fn applied(&self) -> &SlotPose {
        self.pose.applied()
    }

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
        if let Some(applied) = &mut self.pose.applied {
            applied.copy_from_in_place(&self.pose.pose);
        }
    }

    // Ergonomic shortcuts
    pub fn attachment_name(&self) -> Option<&str> {
        self.pose.raw().attachment_name()
    }

    pub fn applied_attachment_name(&self) -> Option<&str> {
        self.pose.applied().attachment_name()
    }

    pub fn attachment(&self) -> Option<&AttachmentData> {
        self.pose.raw().attachment()
    }

    pub fn applied_attachment(&self) -> Option<&AttachmentData> {
        self.pose.applied().attachment()
    }

    pub fn sequence_index(&self) -> i32 {
        self.pose.raw().sequence_index
    }

    pub fn set_sequence_index(&mut self, sequence_index: i32) {
        self.pose.raw_mut().sequence_index = sequence_index;
    }

    pub fn applied_sequence_index(&self) -> i32 {
        self.pose.applied().sequence_index
    }

    pub fn deform(&self) -> &[f32] {
        &self.pose.raw().deform
    }

    pub fn deform_mut(&mut self) -> &mut Vec<f32> {
        &mut self.pose.raw_mut().deform
    }

    pub fn applied_deform(&self) -> &[f32] {
        &self.pose.applied().deform
    }

    pub fn color(&self) -> [f32; 4] {
        self.pose.raw().color
    }

    pub fn color_mut(&mut self) -> &mut [f32; 4] {
        &mut self.pose.raw_mut().color
    }

    pub fn applied_color(&self) -> [f32; 4] {
        self.pose.applied().color
    }

    pub fn has_dark_color(&self) -> bool {
        self.pose.raw().has_dark
    }

    pub fn set_has_dark_color(&mut self, has_dark: bool) {
        self.pose.raw_mut().has_dark = has_dark;
    }

    pub fn applied_has_dark_color(&self) -> bool {
        self.pose.applied().has_dark
    }

    pub fn dark_color(&self) -> [f32; 3] {
        self.pose.raw().dark_color
    }

    pub fn dark_color_mut(&mut self) -> &mut [f32; 3] {
        &mut self.pose.raw_mut().dark_color
    }

    pub fn applied_dark_color(&self) -> [f32; 3] {
        self.pose.applied().dark_color
    }
}
