use std::sync::Arc;

/// Index of an [`EventData`] definition inside [`crate::SkeletonData::events`].
#[derive(Copy, Clone, Debug, Eq, PartialEq, Hash, Ord, PartialOrd)]
pub struct EventDataId(pub u32);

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
    pub fn int_value(&self) -> i32 {
        self.int_value
    }

    pub fn set_int(&mut self, int_value: i32) {
        self.int_value = int_value;
    }

    pub fn float_value(&self) -> f32 {
        self.float_value
    }

    pub fn set_float(&mut self, float_value: f32) {
        self.float_value = float_value;
    }

    pub fn string(&self) -> &str {
        self.string.as_ref()
    }

    #[cfg(any(feature = "json", feature = "binary"))]
    pub(crate) fn string_arc(&self) -> &Arc<str> {
        &self.string
    }

    pub fn set_string(&mut self, string: impl Into<Arc<str>>) {
        self.string = string.into();
    }

    pub fn volume(&self) -> f32 {
        self.volume
    }

    pub fn set_volume(&mut self, volume: f32) {
        self.volume = volume;
    }

    pub fn balance(&self) -> f32 {
        self.balance
    }

    pub fn set_balance(&mut self, balance: f32) {
        self.balance = balance;
    }
}

#[derive(Clone, Debug)]
pub struct EventData {
    id: EventDataId,
    name: String,
    audio_path: Arc<str>,
    setup_pose: EventSetupPose,
}

impl EventData {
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

    pub fn id(&self) -> EventDataId {
        self.id
    }

    pub fn name(&self) -> &str {
        self.name.as_str()
    }

    pub fn setup_pose(&self) -> &EventSetupPose {
        &self.setup_pose
    }

    pub fn setup_pose_mut(&mut self) -> &mut EventSetupPose {
        &mut self.setup_pose
    }

    pub fn audio_path(&self) -> &str {
        self.audio_path.as_ref()
    }

    pub fn set_audio_path(&mut self, audio_path: impl Into<Arc<str>>) {
        self.audio_path = audio_path.into();
    }
}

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

    pub fn data(&self) -> &EventData {
        &self.data
    }

    pub fn data_arc(&self) -> &Arc<EventData> {
        &self.data
    }

    pub fn time(&self) -> f32 {
        self.time
    }

    pub fn int_value(&self) -> i32 {
        self.int_value
    }

    pub fn set_int(&mut self, int_value: i32) {
        self.int_value = int_value;
    }

    pub fn float_value(&self) -> f32 {
        self.float_value
    }

    pub fn set_float(&mut self, float_value: f32) {
        self.float_value = float_value;
    }

    pub fn string(&self) -> &str {
        self.string.as_ref()
    }

    pub fn set_string(&mut self, string: impl Into<Arc<str>>) {
        self.string = string.into();
    }

    pub fn volume(&self) -> f32 {
        self.volume
    }

    pub fn set_volume(&mut self, volume: f32) {
        self.volume = volume;
    }

    pub fn balance(&self) -> f32 {
        self.balance
    }

    pub fn set_balance(&mut self, balance: f32) {
        self.balance = balance;
    }
}

#[derive(Clone, Debug)]
pub struct EventTimeline {
    pub(crate) events: Vec<Event>,
}

impl EventTimeline {
    pub fn from_events(events: Vec<Event>) -> Self {
        Self { events }
    }

    pub fn frame_count(&self) -> usize {
        self.events.len()
    }

    pub fn events(&self) -> &[Event] {
        &self.events
    }

    pub fn set_frame(&mut self, frame: usize, event: Event) {
        if frame == self.events.len() {
            self.events.push(event);
        } else {
            self.events[frame] = event;
        }
    }
}
