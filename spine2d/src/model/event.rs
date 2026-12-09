use std::sync::Arc;

/// Index of an [`EventData`] definition inside [`crate::SkeletonData::events`].
#[derive(Copy, Clone, Debug, Eq, PartialEq, Hash, Ord, PartialOrd)]
pub struct EventDataId(
    /// Zero-based index assigned by the skeleton loader.
    pub u32,
);

/// Default event payload for keys that omit values in an export.
#[derive(Clone, Debug)]
pub struct EventSetupPose {
    int_value: i32,
    float_value: f32,
    string: Arc<str>,
    volume: f32,
    balance: f32,
}

impl Default for EventSetupPose {
    fn default() -> Self {
        Self {
            int_value: 0,
            float_value: 0.0,
            string: Arc::from(""),
            volume: 0.0,
            balance: 0.0,
        }
    }
}

impl EventSetupPose {
    /// Returns the default integer payload.
    pub fn int_value(&self) -> i32 {
        self.int_value
    }

    /// Sets the default integer payload.
    pub fn set_int(&mut self, int_value: i32) {
        self.int_value = int_value;
    }

    /// Returns the default floating-point payload.
    pub fn float_value(&self) -> f32 {
        self.float_value
    }

    /// Sets the default floating-point payload.
    pub fn set_float(&mut self, float_value: f32) {
        self.float_value = float_value;
    }

    /// Borrows the default text payload.
    pub fn string(&self) -> &str {
        self.string.as_ref()
    }

    #[cfg(any(feature = "json", feature = "binary"))]
    pub(crate) fn string_arc(&self) -> &Arc<str> {
        &self.string
    }

    /// Sets the shared default text payload.
    pub fn set_string(&mut self, string: impl Into<Arc<str>>) {
        self.string = string.into();
    }

    /// Returns the default audio gain, with `1.0` representing full volume.
    pub fn volume(&self) -> f32 {
        self.volume
    }

    /// Sets the default audio gain.
    pub fn set_volume(&mut self, volume: f32) {
        self.volume = volume;
    }

    /// Returns the default audio pan, with `-1.0` left, `0.0` center, and `1.0` right.
    pub fn balance(&self) -> f32 {
        self.balance
    }

    /// Sets the default audio pan.
    pub fn set_balance(&mut self, balance: f32) {
        self.balance = balance;
    }
}

/// Named event definition with its default payload and optional audio cue.
#[derive(Clone, Debug)]
pub struct EventData {
    id: EventDataId,
    name: String,
    audio_path: Arc<str>,
    setup_pose: EventSetupPose,
}

impl EventData {
    /// Creates an event definition with empty audio and the default setup payload.
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            id: EventDataId(0),
            name: name.into(),
            audio_path: Arc::from(""),
            setup_pose: EventSetupPose::default(),
        }
    }

    #[cfg(any(test, feature = "json", feature = "binary"))]
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn with_setup_pose(
        id: EventDataId,
        name: impl Into<String>,
        int_value: i32,
        float_value: f32,
        string: impl Into<Arc<str>>,
        audio_path: impl Into<Arc<str>>,
        volume: f32,
        balance: f32,
    ) -> Self {
        Self {
            id,
            name: name.into(),
            audio_path: audio_path.into(),
            setup_pose: EventSetupPose {
                int_value,
                float_value,
                string: string.into(),
                volume,
                balance,
            },
        }
    }

    /// Returns this definition's index in the skeleton's event table for loaded assets.
    pub fn id(&self) -> EventDataId {
        self.id
    }

    /// Returns the exported event name.
    pub fn name(&self) -> &str {
        self.name.as_str()
    }

    /// Borrows the default payload used by the loaders when a key omits values.
    pub fn setup_pose(&self) -> &EventSetupPose {
        &self.setup_pose
    }

    /// Borrows the default payload mutably.
    pub fn setup_pose_mut(&mut self) -> &mut EventSetupPose {
        &mut self.setup_pose
    }

    /// Returns the audio cue path, or an empty string for a non-audio event.
    pub fn audio_path(&self) -> &str {
        self.audio_path.as_ref()
    }

    /// Sets the shared audio cue path. An empty string clears the cue.
    pub fn set_audio_path(&mut self, audio_path: impl Into<Arc<str>>) {
        self.audio_path = audio_path.into();
    }
}

/// Keyed event at an animation time with resolved payload values.
#[derive(Clone, Debug)]
pub struct Event {
    data: Arc<EventData>,
    time: f32,
    int_value: i32,
    float_value: f32,
    string: Arc<str>,
    volume: f32,
    balance: f32,
}

impl Event {
    /// Creates a key at `time` seconds with the supplied definition and an empty, zero-valued
    /// payload.
    pub fn new(time: f32, data: Arc<EventData>) -> Self {
        Self {
            data,
            time,
            int_value: 0,
            float_value: 0.0,
            string: Arc::from(""),
            volume: 0.0,
            balance: 0.0,
        }
    }

    /// Borrows the event definition, including its name and audio path.
    pub fn data(&self) -> &EventData {
        &self.data
    }

    /// Borrows the shared event definition pointer.
    pub fn data_arc(&self) -> &Arc<EventData> {
        &self.data
    }

    /// Returns the key's time in seconds relative to the start of the animation.
    pub fn time(&self) -> f32 {
        self.time
    }

    /// Returns the key's integer payload.
    pub fn int_value(&self) -> i32 {
        self.int_value
    }

    /// Sets the key's integer payload.
    pub fn set_int(&mut self, int_value: i32) {
        self.int_value = int_value;
    }

    /// Returns the key's floating-point payload.
    pub fn float_value(&self) -> f32 {
        self.float_value
    }

    /// Sets the key's floating-point payload.
    pub fn set_float(&mut self, float_value: f32) {
        self.float_value = float_value;
    }

    /// Borrows the key's text payload.
    pub fn string(&self) -> &str {
        self.string.as_ref()
    }

    /// Sets the key's shared text payload.
    pub fn set_string(&mut self, string: impl Into<Arc<str>>) {
        self.string = string.into();
    }

    /// Returns the key's audio gain, with `1.0` representing full volume.
    pub fn volume(&self) -> f32 {
        self.volume
    }

    /// Sets the key's audio gain.
    pub fn set_volume(&mut self, volume: f32) {
        self.volume = volume;
    }

    /// Returns the key's audio pan, with `-1.0` left, `0.0` center, and `1.0` right.
    pub fn balance(&self) -> f32 {
        self.balance
    }

    /// Sets the key's audio pan.
    pub fn set_balance(&mut self, balance: f32) {
        self.balance = balance;
    }
}

/// Ordered event keys fired as animation playback crosses their times.
#[derive(Clone, Debug)]
pub struct EventTimeline {
    pub(crate) events: Vec<Event>,
}

impl EventTimeline {
    /// Takes ownership of events in playback order. Supply them in nondecreasing time order.
    pub fn from_events(events: Vec<Event>) -> Self {
        Self { events }
    }

    /// Returns the number of event keys, including multiple keys at the same time.
    pub fn frame_count(&self) -> usize {
        self.events.len()
    }

    /// Borrows the event keys in stored order.
    pub fn events(&self) -> &[Event] {
        &self.events
    }

    /// Replaces the key at `frame`, or appends when `frame` equals [`Self::frame_count`].
    /// Keep keys in nondecreasing time order.
    ///
    /// # Panics
    ///
    /// Panics when `frame` exceeds the number of keys.
    pub fn set_frame(&mut self, frame: usize, event: Event) {
        if frame == self.events.len() {
            self.events.push(event);
        } else {
            self.events[frame] = event;
        }
    }
}
