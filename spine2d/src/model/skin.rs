use std::sync::Arc;

use indexmap::IndexMap;

use super::{AttachmentData, IdAllocator, SkeletonDataId};

#[derive(Clone, Debug)]
pub struct SkinAttachmentEntry<'a> {
    slot_index: usize,
    placeholder: &'a str,
    attachment: &'a Arc<AttachmentData>,
}

impl<'a> SkinAttachmentEntry<'a> {
    pub fn slot_index(&self) -> usize {
        self.slot_index
    }

    pub fn placeholder(&self) -> &'a str {
        self.placeholder
    }

    pub fn attachment(&self) -> &'a AttachmentData {
        self.attachment.as_ref()
    }

    pub fn attachment_arc(&self) -> &'a Arc<AttachmentData> {
        self.attachment
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
pub enum SkinConstraintKind {
    Ik,
    Transform,
    Path,
    Physics,
    Slider,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
pub struct SkinConstraintEntry {
    pub kind: SkinConstraintKind,
    pub index: usize,
}

impl SkinConstraintEntry {
    pub const fn new(kind: SkinConstraintKind, index: usize) -> Self {
        Self { kind, index }
    }

    pub fn kind(&self) -> SkinConstraintKind {
        self.kind
    }

    pub fn index(&self) -> usize {
        self.index
    }
}

pub struct SkinAttachmentEntries<'a> {
    slots: std::iter::Enumerate<std::slice::Iter<'a, IndexMap<String, Arc<AttachmentData>>>>,
    current: Option<(usize, indexmap::map::Iter<'a, String, Arc<AttachmentData>>)>,
}

impl<'a> SkinAttachmentEntries<'a> {
    fn new(attachments: &'a [IndexMap<String, Arc<AttachmentData>>]) -> Self {
        Self {
            slots: attachments.iter().enumerate(),
            current: None,
        }
    }
}

impl<'a> Iterator for SkinAttachmentEntries<'a> {
    type Item = SkinAttachmentEntry<'a>;

    fn next(&mut self) -> Option<Self::Item> {
        loop {
            if let Some((slot_index, slot_map)) = &mut self.current
                && let Some((placeholder, attachment)) = slot_map.next()
            {
                return Some(SkinAttachmentEntry {
                    slot_index: *slot_index,
                    placeholder: placeholder.as_str(),
                    attachment,
                });
            }

            self.current = self
                .slots
                .next()
                .map(|(slot_index, slot_map)| (slot_index, slot_map.iter()));
            self.current.as_ref()?;
        }
    }
}

/// Skin attachment, bone, and constraint table.
///
/// Preserves the exact insertion order of constraints across all 5 constraint kinds and stores
/// attachments as `Arc<AttachmentData>` so [`Self::add_skin`] shares attachments cheaply (matching
/// upstream `Skin::addSkin`) while [`Self::copy_skin`] produces independent copies / linked meshes
/// (matching upstream `Skin::copySkin`).
#[derive(Clone, Debug)]
pub struct SkinData {
    pub(crate) skeleton_data_id: Option<SkeletonDataId>,
    pub(crate) name: Arc<str>,
    pub(crate) color: [f32; 4],
    pub(crate) attachments: Vec<IndexMap<String, Arc<AttachmentData>>>,
    pub(crate) bones: Vec<usize>,
    pub(crate) constraints: Vec<SkinConstraintEntry>,
    pub(crate) copy_id_alloc: IdAllocator,
}

impl SkinData {
    pub const DEFAULT_COLOR: [f32; 4] = [0.99607843, 0.61960787, 0.30980393, 1.0];

    pub fn new(name: impl Into<Arc<str>>) -> Self {
        Self {
            skeleton_data_id: None,
            name: name.into(),
            color: Self::DEFAULT_COLOR,
            attachments: Vec::new(),
            bones: Vec::new(),
            constraints: Vec::new(),
            copy_id_alloc: IdAllocator::new(),
        }
    }

    /// Creates an empty runtime custom skin bound to `skeleton_data_id` for mix-and-match use.
    pub fn for_skeleton(name: impl Into<Arc<str>>, skeleton_data_id: SkeletonDataId) -> Self {
        let mut skin = Self::new(name);
        skin.skeleton_data_id = Some(skeleton_data_id);
        skin
    }

    pub fn skeleton_data_id(&self) -> Option<SkeletonDataId> {
        self.skeleton_data_id
    }

    pub fn name(&self) -> &str {
        self.name.as_ref()
    }

    pub(crate) fn name_arc(&self) -> &Arc<str> {
        &self.name
    }

    pub fn color(&self) -> [f32; 4] {
        self.color
    }

    pub fn color_mut(&mut self) -> &mut [f32; 4] {
        &mut self.color
    }

    pub fn attachments(&self) -> SkinAttachmentEntries<'_> {
        SkinAttachmentEntries::new(&self.attachments)
    }

    /// Ordered constraint references in exact file/insertion order.
    pub fn constraints(&self) -> &[SkinConstraintEntry] {
        &self.constraints
    }

    pub fn constraints_mut(&mut self) -> &mut Vec<SkinConstraintEntry> {
        &mut self.constraints
    }

    pub fn bones(&self) -> &[usize] {
        &self.bones
    }

    pub fn bones_mut(&mut self) -> &mut Vec<usize> {
        &mut self.bones
    }

    /// Merges `other` into `self` by sharing attachment `Arc`s (O(1) per attachment, matching
    /// upstream `Skin::addSkin`).
    pub fn add_skin(&mut self, other: &SkinData) {
        if self.skeleton_data_id.is_none() {
            self.skeleton_data_id = other.skeleton_data_id;
        }
        for &bone in &other.bones {
            if !self.bones.contains(&bone) {
                self.bones.push(bone);
            }
        }
        for &entry in &other.constraints {
            if !self.constraints.contains(&entry) {
                self.constraints.push(entry);
            }
        }
        if self.attachments.len() < other.attachments.len() {
            self.attachments
                .resize_with(other.attachments.len(), IndexMap::new);
        }
        for (slot_index, slot_map) in other.attachments.iter().enumerate() {
            for (key, attachment) in slot_map {
                self.attachments[slot_index].insert(key.clone(), Arc::clone(attachment));
            }
        }
    }

    /// Copies all bones, constraints, and attachments from `other` into `self` (creating linked
    /// mesh copies for `MeshAttachmentData` and fresh copies for all other attachment types,
    /// matching upstream `Skin::copySkin`).
    pub fn copy_skin(&mut self, other: &SkinData) {
        if self.skeleton_data_id.is_none() {
            self.skeleton_data_id = other.skeleton_data_id;
        }
        for &bone in &other.bones {
            if !self.bones.contains(&bone) {
                self.bones.push(bone);
            }
        }
        for &entry in &other.constraints {
            if !self.constraints.contains(&entry) {
                self.constraints.push(entry);
            }
        }
        if self.attachments.len() < other.attachments.len() {
            self.attachments
                .resize_with(other.attachments.len(), IndexMap::new);
        }
        // Start local copy IDs above the high bit range to guarantee no collision with loaded IDs.
        for (slot_index, slot_map) in other.attachments.iter().enumerate() {
            for (key, attachment) in slot_map {
                let copy_id = 0x8000_0000u32 | self.copy_id_alloc.next_attachment_id();
                let copied = Arc::new(attachment.copy_for_skin(copy_id));
                self.attachments[slot_index].insert(key.clone(), copied);
            }
        }
    }

    pub fn set_attachment(
        &mut self,
        slot_index: usize,
        attachment_name: impl Into<String>,
        attachment: impl Into<Arc<AttachmentData>>,
    ) {
        if self.attachments.len() <= slot_index {
            self.attachments.resize_with(slot_index + 1, IndexMap::new);
        }
        self.attachments[slot_index].insert(attachment_name.into(), attachment.into());
    }

    pub fn attachment(&self, slot_index: usize, attachment_name: &str) -> Option<&AttachmentData> {
        self.attachment_arc(slot_index, attachment_name)
            .map(Arc::as_ref)
    }

    pub fn attachment_arc(
        &self,
        slot_index: usize,
        attachment_name: &str,
    ) -> Option<&Arc<AttachmentData>> {
        self.attachments
            .get(slot_index)
            .and_then(|slot_map| slot_map.get(attachment_name))
    }

    pub fn find_names_for_slot(&self, slot_index: usize, names: &mut Vec<String>) {
        if let Some(slot_map) = self.attachments.get(slot_index) {
            names.extend(slot_map.keys().cloned());
        }
    }

    pub fn find_attachments_for_slot<'a>(
        &'a self,
        slot_index: usize,
        attachments: &mut Vec<&'a AttachmentData>,
    ) {
        if let Some(slot_map) = self.attachments.get(slot_index) {
            attachments.extend(slot_map.values().map(Arc::as_ref));
        }
    }

    pub fn remove_attachment(&mut self, slot_index: usize, attachment_name: &str) {
        if let Some(slot_map) = self.attachments.get_mut(slot_index) {
            slot_map.shift_remove(attachment_name);
        }
    }
}
