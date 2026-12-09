use std::collections::BTreeMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};

use indexmap::IndexMap;

use crate::Error;

use super::{AttachmentData, SkeletonDataId};

/// Process-wide monotonic high-bit attachment ID generator for runtime `SkinData::copy_skin`
/// clones so independently copied skins never collide on attachment identity.
static NEXT_COPY_ATTACHMENT_ID: AtomicU32 = AtomicU32::new(1);

fn next_copy_attachment_id() -> u32 {
    let raw = NEXT_COPY_ATTACHMENT_ID.fetch_add(1, Ordering::Relaxed);
    0x8000_0000u32 | (raw & 0x7fff_ffffu32)
}

/// Borrowed attachment and its lookup key within a skin.
#[derive(Clone, Debug)]
pub struct SkinAttachmentEntry<'a> {
    slot_index: usize,
    placeholder: &'a str,
    attachment: &'a Arc<AttachmentData>,
}

impl<'a> SkinAttachmentEntry<'a> {
    /// Returns the index of the slot to which the entry belongs.
    pub fn slot_index(&self) -> usize {
        self.slot_index
    }

    /// Returns the skin placeholder name used to resolve this attachment.
    pub fn placeholder(&self) -> &'a str {
        self.placeholder
    }

    /// Borrows the resolved attachment data.
    pub fn attachment(&self) -> &'a AttachmentData {
        self.attachment.as_ref()
    }

    /// Borrows the shared attachment pointer, which can be cloned to retain the data.
    pub fn attachment_arc(&self) -> &'a Arc<AttachmentData> {
        self.attachment
    }
}

/// Identifies the constraint table addressed by a skin constraint entry.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
pub enum SkinConstraintKind {
    /// Inverse kinematics constraints.
    Ik,
    /// Transform constraints.
    Transform,
    /// Path constraints.
    Path,
    /// Physics constraints.
    Physics,
    /// Slider constraints.
    Slider,
}

/// Reference to a skin-enabled constraint by table and index.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
pub struct SkinConstraintEntry {
    /// Constraint table to index into.
    pub kind: SkinConstraintKind,
    /// Zero-based index within the selected constraint table.
    pub index: usize,
}

impl SkinConstraintEntry {
    /// Creates a reference to a constraint in the selected table.
    pub const fn new(kind: SkinConstraintKind, index: usize) -> Self {
        Self { kind, index }
    }

    /// Returns the constraint table this entry addresses.
    pub fn kind(&self) -> SkinConstraintKind {
        self.kind
    }

    /// Returns the zero-based index in [`Self::kind`]'s table.
    pub fn index(&self) -> usize {
        self.index
    }
}

/// Iterator over a skin's attachments, ordered by slot index and then insertion order.
pub struct SkinAttachmentEntries<'a> {
    slots: std::collections::btree_map::Iter<'a, usize, IndexMap<String, Arc<AttachmentData>>>,
    current: Option<(usize, indexmap::map::Iter<'a, String, Arc<AttachmentData>>)>,
}

impl<'a> SkinAttachmentEntries<'a> {
    fn new(attachments: &'a BTreeMap<usize, IndexMap<String, Arc<AttachmentData>>>) -> Self {
        Self {
            slots: attachments.iter(),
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
                .map(|(&slot_index, slot_map)| (slot_index, slot_map.iter()));
            self.current.as_ref()?;
        }
    }
}

/// Skin attachment, bone, and constraint table.
///
/// Uses sparse per-slot buckets so skeletons with many slots and sparse skins consume memory
/// proportional only to populated slots. Preserves the exact insertion order of constraints across
/// all 5 constraint kinds and stores attachments as `Arc<AttachmentData>` so [`Self::add_skin`]
/// shares attachments cheaply (matching upstream `Skin::addSkin`) while [`Self::copy_skin`]
/// produces independent copies / linked meshes (matching upstream `Skin::copySkin`).
#[derive(Clone, Debug)]
pub struct SkinData {
    pub(crate) skeleton_data_id: Option<SkeletonDataId>,
    pub(crate) name: Arc<str>,
    pub(crate) color: [f32; 4],
    pub(crate) attachments: BTreeMap<usize, IndexMap<String, Arc<AttachmentData>>>,
    pub(crate) bones: Vec<usize>,
    pub(crate) constraints: Vec<SkinConstraintEntry>,
}

impl SkinData {
    /// Default RGBA display color for a skin.
    pub const DEFAULT_COLOR: [f32; 4] = [0.99607843, 0.61960787, 0.30980393, 1.0];

    /// Creates an empty named skin without an asset binding. Use [`Self::for_skeleton`] to bind it.
    pub fn new(name: impl Into<Arc<str>>) -> Self {
        Self {
            skeleton_data_id: None,
            name: name.into(),
            color: Self::DEFAULT_COLOR,
            attachments: BTreeMap::new(),
            bones: Vec::new(),
            constraints: Vec::new(),
        }
    }

    /// Creates an empty runtime custom skin bound to `skeleton_data_id` for mix-and-match use.
    pub fn for_skeleton(name: impl Into<Arc<str>>, skeleton_data_id: SkeletonDataId) -> Self {
        let mut skin = Self::new(name);
        skin.skeleton_data_id = Some(skeleton_data_id);
        skin
    }

    /// Returns the owner identity when this skin is bound to a skeleton asset.
    pub fn skeleton_data_id(&self) -> Option<SkeletonDataId> {
        self.skeleton_data_id
    }

    /// Returns the skin name used for lookup and display.
    pub fn name(&self) -> &str {
        self.name.as_ref()
    }

    pub(crate) fn name_arc(&self) -> &Arc<str> {
        &self.name
    }

    /// Returns the skin's RGBA display color.
    pub fn color(&self) -> [f32; 4] {
        self.color
    }

    /// Borrows the skin's display color mutably.
    pub fn color_mut(&mut self) -> &mut [f32; 4] {
        &mut self.color
    }

    /// Iterates over the slot and placeholder keys with their attachments.
    pub fn attachments(&self) -> SkinAttachmentEntries<'_> {
        SkinAttachmentEntries::new(&self.attachments)
    }

    /// Ordered constraint references in exact file/insertion order.
    pub fn constraints(&self) -> &[SkinConstraintEntry] {
        &self.constraints
    }

    /// Borrows the ordered constraint references mutably.
    pub fn constraints_mut(&mut self) -> &mut Vec<SkinConstraintEntry> {
        &mut self.constraints
    }

    /// Returns indices of bones enabled by this skin.
    pub fn bones(&self) -> &[usize] {
        &self.bones
    }

    /// Borrows the indices of skin-enabled bones mutably.
    pub fn bones_mut(&mut self) -> &mut Vec<usize> {
        &mut self.bones
    }

    fn check_compatible_owner(&self, other: &SkinData, context: &'static str) -> Result<(), Error> {
        if let (Some(expected), Some(actual)) = (self.skeleton_data_id, other.skeleton_data_id)
            && expected != actual
        {
            return Err(Error::SkeletonDataMismatch { context });
        }
        Ok(())
    }

    /// Merges `other` into `self` by sharing attachment `Arc`s (O(1) per attachment, matching
    /// upstream `Skin::addSkin`).
    ///
    /// Fails atomically with [`Error::SkeletonDataMismatch`] if both skins are bound to different
    /// [`crate::SkeletonData`] instances.
    pub fn add_skin(&mut self, other: &SkinData) -> Result<(), Error> {
        self.check_compatible_owner(other, "SkinData::add_skin")?;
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
        for (&slot_index, slot_map) in &other.attachments {
            let dst = self.attachments.entry(slot_index).or_default();
            for (key, attachment) in slot_map {
                dst.insert(key.clone(), Arc::clone(attachment));
            }
        }
        Ok(())
    }

    /// Copies all bones, constraints, and attachments from `other` into `self` (creating linked
    /// mesh copies for `MeshAttachmentData` and fresh copies for all other attachment types,
    /// matching upstream `Skin::copySkin`).
    ///
    /// Fails atomically with [`Error::SkeletonDataMismatch`] if both skins are bound to different
    /// [`crate::SkeletonData`] instances.
    pub fn copy_skin(&mut self, other: &SkinData) -> Result<(), Error> {
        self.check_compatible_owner(other, "SkinData::copy_skin")?;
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
        for (&slot_index, slot_map) in &other.attachments {
            let dst = self.attachments.entry(slot_index).or_default();
            for (key, attachment) in slot_map {
                let copy_id = next_copy_attachment_id();
                let copied = Arc::new(attachment.copy_for_skin(copy_id));
                dst.insert(key.clone(), copied);
            }
        }
        Ok(())
    }

    /// Inserts or replaces the attachment for a slot index and placeholder name.
    pub fn set_attachment(
        &mut self,
        slot_index: usize,
        attachment_name: impl Into<String>,
        attachment: impl Into<Arc<AttachmentData>>,
    ) {
        self.attachments
            .entry(slot_index)
            .or_default()
            .insert(attachment_name.into(), attachment.into());
    }

    /// Looks up an attachment by slot index and placeholder name.
    pub fn attachment(&self, slot_index: usize, attachment_name: &str) -> Option<&AttachmentData> {
        self.attachment_arc(slot_index, attachment_name)
            .map(Arc::as_ref)
    }

    /// Borrows the shared attachment pointer for a slot index and placeholder name.
    pub fn attachment_arc(
        &self,
        slot_index: usize,
        attachment_name: &str,
    ) -> Option<&Arc<AttachmentData>> {
        self.attachments
            .get(&slot_index)
            .and_then(|slot_map| slot_map.get(attachment_name))
    }

    /// Appends the slot's placeholder names to `names` in insertion order.
    pub fn find_names_for_slot(&self, slot_index: usize, names: &mut Vec<String>) {
        if let Some(slot_map) = self.attachments.get(&slot_index) {
            names.extend(slot_map.keys().cloned());
        }
    }

    /// Appends borrowed attachments for the slot to `attachments` in insertion order.
    pub fn find_attachments_for_slot<'a>(
        &'a self,
        slot_index: usize,
        attachments: &mut Vec<&'a AttachmentData>,
    ) {
        if let Some(slot_map) = self.attachments.get(&slot_index) {
            attachments.extend(slot_map.values().map(Arc::as_ref));
        }
    }

    /// Removes the entry for this slot and placeholder if it exists.
    pub fn remove_attachment(&mut self, slot_index: usize, attachment_name: &str) {
        let should_remove_bucket = if let Some(slot_map) = self.attachments.get_mut(&slot_index) {
            slot_map.shift_remove(attachment_name);
            slot_map.is_empty()
        } else {
            false
        };
        if should_remove_bucket {
            self.attachments.remove(&slot_index);
        }
    }
}
