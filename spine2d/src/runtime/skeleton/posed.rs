/// Generic raw/applied pose container mirroring upstream `spine::Posed<T>`.
///
/// - When **unconstrained** (`applied.is_none()`), `applied()` / `applied_mut()` alias `pose`,
///   so mutating the applied pose mutates the raw pose directly (identical to `spine-cpp`
///   `_appliedPose = &_pose`).
/// - When **constrained** (`applied.is_some()`), `applied` holds an independent copy that is
///   reset in-place from `pose` via [`Clone::clone_from`] at the start of every
///   `update_world_transform_with_physics` call (zero heap allocations in steady state).
#[derive(Clone, Debug)]
pub(crate) struct Posed<T: Clone> {
    pub(crate) pose: T,
    pub(crate) applied: Option<T>,
}

impl<T: Clone> Posed<T> {
    #[inline]
    pub(crate) fn new(pose: T) -> Self {
        Self {
            pose,
            applied: None,
        }
    }

    #[inline]
    pub(crate) fn set_constrained(&mut self, constrained: bool) {
        if constrained {
            if let Some(applied) = &mut self.applied {
                applied.clone_from(&self.pose);
            } else {
                self.applied = Some(self.pose.clone());
            }
        } else {
            self.applied = None;
        }
    }

    #[inline]
    pub(crate) fn reset_constrained(&mut self) {
        if let Some(applied) = &mut self.applied {
            applied.clone_from(&self.pose);
        }
    }

    #[inline]
    pub(crate) fn raw(&self) -> &T {
        &self.pose
    }

    #[inline]
    pub(crate) fn raw_mut(&mut self) -> &mut T {
        &mut self.pose
    }

    #[inline]
    pub(crate) fn applied(&self) -> &T {
        self.applied.as_ref().unwrap_or(&self.pose)
    }

    #[inline]
    pub(crate) fn applied_mut(&mut self) -> &mut T {
        self.applied.as_mut().unwrap_or(&mut self.pose)
    }

    #[inline]
    pub(crate) fn get(&self, applied_pose: bool) -> &T {
        if applied_pose {
            self.applied()
        } else {
            self.raw()
        }
    }

    #[inline]
    pub(crate) fn get_mut(&mut self, applied_pose: bool) -> &mut T {
        if applied_pose {
            self.applied_mut()
        } else {
            self.raw_mut()
        }
    }
}
