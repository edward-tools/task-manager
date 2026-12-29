//! 程式圖示的貼圖快取：依 `Arc` 位址，同一張只建一次；圖示沒人用了就釋放。

use std::collections::HashMap;
use std::sync::{Arc, Weak};

use gpui_kit::{App, RenderImage};
use tm_core::{IconImage, Reading};

/// 整張幾乎全白或全黑的圖示：在同色的底上要墊一層才看得到。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    Light,
    Dark,
}

#[derive(Clone, Debug)]
pub struct Icon {
    pub image: Arc<RenderImage>,
    pub tone: Option<Tone>,
}

/// 只看不透明的像素，取平均亮度。
fn tone(icon: &IconImage) -> Option<Tone> {
    let (mut sum, mut count) = (0u64, 0u64);
    for p in icon.bgra.as_chunks::<4>().0 {
        if p[3] > 128 {
            sum += (u64::from(p[0]) * 7 + u64::from(p[1]) * 72 + u64::from(p[2]) * 21) / 100;
            count += 1;
        }
    }
    match sum.checked_div(count)? {
        210.. => Some(Tone::Light),
        ..=45 => Some(Tone::Dark),
        _ => None,
    }
}

#[derive(Default)]
pub struct IconCache {
    /// 記著 `Weak`，那塊位址在清掉之前不會被別的圖示重用。
    slots: HashMap<usize, (Weak<IconImage>, Option<Icon>)>,
}

fn upload(icon: &IconImage) -> Option<Icon> {
    // GPUI 要的就是非預乘 BGRA。長度不對的不畫。
    let buffer = image::RgbaImage::from_raw(icon.width, icon.height, icon.bgra.to_vec())?;
    Some(Icon {
        image: Arc::new(RenderImage::new(smallvec::smallvec![image::Frame::new(
            buffer
        )])),
        tone: tone(icon),
    })
}

impl IconCache {
    /// 拿不到就回 `None`，畫面用通用圖示。
    pub fn get(&mut self, icon: &Reading<Arc<IconImage>>) -> Option<Icon> {
        let icon = icon.get()?;
        self.slots
            .entry(Arc::as_ptr(icon) as usize)
            .or_insert_with(|| (Arc::downgrade(icon), upload(icon)))
            .1
            .clone()
    }

    pub fn sweep(&mut self, cx: &mut App) {
        self.slots.retain(|_, (alive, image)| {
            let keep = alive.strong_count() > 0;
            if !keep && let Some(image) = image.take() {
                cx.defer(move |cx| cx.drop_image(image.image, None));
            }
            keep
        });
    }

    pub fn len(&self) -> usize {
        self.slots.len()
    }

    pub fn is_empty(&self) -> bool {
        self.slots.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_nearly_white_or_black_icons_need_a_backdrop() {
        let solid = |v: u8| IconImage {
            width: 1,
            height: 1,
            bgra: vec![v, v, v, 255].into(),
        };
        assert_eq!(tone(&solid(250)), Some(Tone::Light));
        assert_eq!(tone(&solid(10)), Some(Tone::Dark));
        assert_eq!(tone(&solid(128)), None);
    }
}
