//! Frame by frame decoding of the animated usage picture of the help window.

use std::io::Cursor;
use std::time::Duration;

use gif::{ColorOutput, DecodeOptions, Decoder, DisposalMethod};

/// Why the picture cannot be shown.
#[derive(Debug, thiserror::Error)]
pub enum AnimationError {
    #[error("the picture cannot be decoded")]
    Decode(#[from] gif::DecodingError),
    #[error("the picture has no frames")]
    Empty,
}

/// The area a frame covers, in canvas pixels.
#[derive(Debug, Clone, Copy)]
struct Area {
    left: usize,
    top: usize,
    width: usize,
    height: usize,
}

/// A looping GIF composited one frame at a time, so that only one canvas is
/// held in memory.
pub struct Animation {
    data: &'static [u8],
    decoder: Decoder<Cursor<&'static [u8]>>,
    width: usize,
    height: usize,
    /// RGBA, row by row.
    canvas: Vec<u8>,
    /// How to undo the previous frame before drawing the next one.
    previous: Option<(Area, DisposalMethod, Vec<u8>)>,
}

impl std::fmt::Debug for Animation {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("Animation")
            .field("width", &self.width)
            .field("height", &self.height)
            .finish_non_exhaustive()
    }
}

fn decoder(data: &'static [u8]) -> Result<Decoder<Cursor<&'static [u8]>>, gif::DecodingError> {
    let mut options = DecodeOptions::new();
    options.set_color_output(ColorOutput::RGBA);
    options.read_info(Cursor::new(data))
}

impl Animation {
    /// # Errors
    ///
    /// When `data` is not a GIF.
    pub fn new(data: &'static [u8]) -> Result<Self, AnimationError> {
        let decoder = decoder(data)?;
        let (width, height) = (usize::from(decoder.width()), usize::from(decoder.height()));
        Ok(Self {
            data,
            decoder,
            width,
            height,
            canvas: vec![0; width * height * 4],
            previous: None,
        })
    }

    pub fn size(&self) -> (u32, u32) {
        (self.width as u32, self.height as u32)
    }

    /// The current picture as RGBA.
    pub fn canvas(&self) -> &[u8] {
        &self.canvas
    }

    /// Draws the next frame, starting over after the last one, and returns
    /// how long to show it.
    ///
    /// # Errors
    ///
    /// When the data is damaged or holds no frame.
    pub fn advance(&mut self) -> Result<Duration, AnimationError> {
        let restarted = if self.decoder.next_frame_info()?.is_none() {
            self.decoder = decoder(self.data)?;
            self.canvas.fill(0);
            self.previous = None;
            if self.decoder.next_frame_info()?.is_none() {
                return Err(AnimationError::Empty);
            }
            true
        } else {
            false
        };

        // `next_frame_info` consumed the header; read the pixels.
        let mut pixels = vec![0; self.decoder.buffer_size()];
        self.decoder.read_into_buffer(&mut pixels)?;
        let Some(frame) = self.current_frame() else {
            return Err(AnimationError::Empty);
        };
        let (area, disposal, delay) = frame;
        if !restarted {
            self.dispose();
        }

        let saved = if disposal == DisposalMethod::Previous {
            self.copy_area(area)
        } else {
            Vec::new()
        };
        for row in 0..area.height {
            for column in 0..area.width {
                let source = (row * area.width + column) * 4;
                let Some(pixel) = pixels.get(source..source + 4) else {
                    continue;
                };
                let (x, y) = (area.left + column, area.top + row);
                if pixel[3] != 0 && x < self.width && y < self.height {
                    let target = (y * self.width + x) * 4;
                    self.canvas[target..target + 4].copy_from_slice(pixel);
                }
            }
        }
        self.previous = Some((area, disposal, saved));

        // Browsers and WpfAnimatedGif treat very short delays as 100 ms.
        let hundredths = if delay < 2 { 10 } else { delay };
        Ok(Duration::from_millis(u64::from(hundredths) * 10))
    }

    fn current_frame(&self) -> Option<(Area, DisposalMethod, u16)> {
        let frame = self.decoder.current_frame_info()?;
        let area = Area {
            left: usize::from(frame.left),
            top: usize::from(frame.top),
            width: usize::from(frame.width),
            height: usize::from(frame.height),
        };
        Some((area, frame.dispose, frame.delay))
    }

    fn dispose(&mut self) {
        let Some((area, disposal, saved)) = self.previous.take() else {
            return;
        };
        let width = self.clipped_width(area);
        for row in 0..area.height {
            let y = area.top + row;
            if y >= self.height {
                break;
            }
            let start = (y * self.width + area.left) * 4;
            match disposal {
                DisposalMethod::Background if width > 0 => {
                    self.canvas[start..start + width * 4].fill(0);
                }
                DisposalMethod::Previous if width > 0 => {
                    let from = row * width * 4;
                    if let Some(line) = saved.get(from..from + width * 4) {
                        self.canvas[start..start + width * 4].copy_from_slice(line);
                    }
                }
                _ => {}
            }
        }
    }

    fn clipped_width(&self, area: Area) -> usize {
        area.width.min(self.width.saturating_sub(area.left))
    }

    fn copy_area(&self, area: Area) -> Vec<u8> {
        let width = self.clipped_width(area);
        (area.top..(area.top + area.height).min(self.height))
            .flat_map(|y| {
                let start = (y * self.width + area.left) * 4;
                self.canvas.get(start..start + width * 4).unwrap_or(&[])
            })
            .copied()
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    static USAGE: &[u8] = include_bytes!("../assets/FileConverterUsage.gif");

    #[test]
    fn the_usage_picture_plays_and_starts_over() {
        let mut animation = Animation::new(USAGE).expect("a GIF");
        assert_eq!(animation.size(), (1201, 882));
        let first_delay = animation.advance().expect("first frame");
        let first = animation.canvas().to_vec();
        assert!(first.chunks(4).all(|pixel| pixel[3] == 255));
        let mut changed = false;
        for _ in 0..99 {
            animation.advance().expect("frame");
            changed |= animation.canvas() != first;
        }
        assert!(changed);
        assert_eq!(animation.advance().expect("first again"), first_delay);
        assert_eq!(animation.canvas(), first);
    }
}
