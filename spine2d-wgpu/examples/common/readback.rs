use std::sync::mpsc;
use std::time::Duration;

use spine2d_wgpu::wgpu;

pub struct Readback {
    buffer: wgpu::Buffer,
    extent: wgpu::Extent3d,
    row_bytes: u32,
    padded_row_bytes: u32,
}

impl Readback {
    pub fn new(
        device: &wgpu::Device,
        extent: wgpu::Extent3d,
        bytes_per_pixel: u32,
    ) -> Result<Self, String> {
        let row_bytes = extent.width * bytes_per_pixel;
        let alignment = wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
        let padded_row_bytes = row_bytes.div_ceil(alignment) * alignment;
        let size = u64::from(padded_row_bytes) * u64::from(extent.height);
        if size > device.limits().max_buffer_size {
            return Err(format!(
                "GPU readback requires {size} bytes, exceeding the device buffer limit"
            ));
        }
        let buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Spine offscreen readback"),
            size,
            usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        Ok(Self {
            buffer,
            extent,
            row_bytes,
            padded_row_bytes,
        })
    }

    pub fn copy_from(&self, encoder: &mut wgpu::CommandEncoder, texture: &wgpu::Texture) {
        encoder.copy_texture_to_buffer(
            texture.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &self.buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(self.padded_row_bytes),
                    rows_per_image: Some(self.extent.height),
                },
            },
            self.extent,
        );
    }

    pub fn read(
        &self,
        device: &wgpu::Device,
        submission: Option<wgpu::SubmissionIndex>,
    ) -> Result<Vec<u8>, String> {
        let submission = submission.ok_or("Offscreen GPU submission failed")?;
        let timeout = Duration::from_secs(10);
        let (sender, receiver) = mpsc::channel();
        let slice = self.buffer.slice(..);
        slice.map_async(wgpu::MapMode::Read, move |result| {
            let _ = sender.send(result);
        });
        device
            .poll(wgpu::PollType::Wait {
                submission_index: Some(submission),
                timeout: Some(timeout),
            })
            .map_err(|e| format!("Wait for offscreen render: {e}"))?;
        receiver
            .recv_timeout(timeout)
            .map_err(|e| format!("Readback callback: {e}"))?
            .map_err(|e| format!("Map readback buffer: {e}"))?;
        let data = slice
            .get_mapped_range()
            .map_err(|e| format!("Read mapped buffer: {e}"))?;
        let mut pixels = Vec::with_capacity(self.row_bytes as usize * self.extent.height as usize);
        for row in data.chunks_exact(self.padded_row_bytes as usize) {
            pixels.extend_from_slice(&row[..self.row_bytes as usize]);
        }
        drop(data);
        self.buffer.unmap();
        Ok(pixels)
    }
}
